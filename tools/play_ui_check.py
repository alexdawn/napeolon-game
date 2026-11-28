#!/usr/bin/env python3
"""UI smoke test for viewer/play.html: plays whole games through the page's DOM in headless
Chrome (clicks on the hot-seat cover, territories, sea zones, popover, dialog and buttons),
checking that card faces are never shown under the cover and that no action is rejected. The
naval games build ships, load, sail, fight at sea, unload and land through the page.

Needs google-chrome (or chromium) and a running play server:
    cargo run --release -p play -- --port 8077 &
    python3 tools/play_ui_check.py --url http://localhost:8077 [--shots DIR]

Standard library only: it speaks the Chrome DevTools Protocol over a hand-rolled websocket.
"""
import argparse, base64, json, os, random, shutil, socket, struct, subprocess, sys, tempfile, time, urllib.request


class CDP:
    def __init__(self, port, profile, size='1300,1000'):
        chrome = shutil.which('google-chrome') or shutil.which('chromium') or shutil.which('chromium-browser')
        if not chrome:
            sys.exit('no google-chrome/chromium found')
        self.proc = subprocess.Popen([chrome, '--headless=new', '--disable-gpu', '--no-sandbox',
            f'--remote-debugging-port={port}', f'--user-data-dir={profile}', f'--window-size={size}', 'about:blank'],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        page = None
        for _ in range(100):
            try:
                tabs = json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json'))
                page = [t for t in tabs if t['type'] == 'page'][0]
                break
            except Exception:
                time.sleep(0.1)
        url = page['webSocketDebuggerUrl']
        host, path = url[len('ws://'):].split('/', 1)
        h, p = host.split(':')
        self.sock = socket.create_connection((h, int(p)))
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall((f'GET /{path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n'
                           f'Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n').encode())
        buf = b''
        while b'\r\n\r\n' not in buf:
            buf += self.sock.recv(4096)
        self.rest = buf.split(b'\r\n\r\n', 1)[1]
        self.id = 0
        self.events = []
        self.call('Runtime.enable')
        self.call('Page.enable')

    def _exact(self, n):
        while len(self.rest) < n:
            d = self.sock.recv(1 << 16)
            if not d:
                raise EOFError
            self.rest += d
        out, self.rest = self.rest[:n], self.rest[n:]
        return out

    def _recv(self):
        data = b''
        while True:
            b1, b2 = self._exact(2)
            n = b2 & 0x7f
            if n == 126:
                n = struct.unpack('>H', self._exact(2))[0]
            elif n == 127:
                n = struct.unpack('>Q', self._exact(8))[0]
            data += self._exact(n)
            if b1 & 0x80:
                return json.loads(data)

    def _send(self, obj):
        payload = json.dumps(obj).encode()
        mask = os.urandom(4)
        n = len(payload)
        if n < 126:
            hdr = bytes([0x81, 0x80 | n])
        elif n < 65536:
            hdr = bytes([0x81, 0x80 | 126]) + struct.pack('>H', n)
        else:
            hdr = bytes([0x81, 0x80 | 127]) + struct.pack('>Q', n)
        self.sock.sendall(hdr + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

    def call(self, method, **params):
        self.id += 1
        my = self.id
        self._send({'id': my, 'method': method, 'params': params})
        while True:
            m = self._recv()
            if m.get('id') == my:
                if 'error' in m:
                    raise RuntimeError(m['error'])
                return m.get('result', {})
            self.events.append(m)

    def js(self, expr):
        r = self.call('Runtime.evaluate', expression=expr, awaitPromise=True, returnByValue=True)
        if 'exceptionDetails' in r:
            raise RuntimeError(r['exceptionDetails'].get('exception', {}).get('description') or r['exceptionDetails'])
        return r['result'].get('value')

    def shot(self, path):
        open(path, 'wb').write(base64.b64decode(self.call('Page.captureScreenshot', format='png')['data']))

    def errors(self):
        out = []
        for e in self.events:
            if e.get('method') == 'Runtime.exceptionThrown':
                out.append(e['params']['exceptionDetails'].get('exception', {}).get('description'))
            if e.get('method') == 'Runtime.consoleAPICalled' and e['params']['type'] == 'error':
                out.append(' '.join(str(a.get('value', a.get('description'))) for a in e['params']['args']))
        return out

    def close(self):
        self.proc.terminate()


STATE = """(() => { const P = window.__play; const p = P.g.prompt;
  return {finished: P.g.finished, error: P.g.error, cover: !document.getElementById('cover').hidden, ready: P.inputReady(),
    mode: p ? (p.occupy ? 'occupy' : p.trade && p.trade.forced ? 'trade' : p.place ? (p.phase === 'setup_place' ? 'setup' : 'place') : p.phase) : null,
    hl: P.ctl.highlight(), sets: p && p.trade ? p.trade.sets.length : 0, seat: p ? p.seat : null,
    faces: document.querySelectorAll('#hand .tcard:not(.back)').length, hand: p ? p.hand.length : 0,
    popover: !document.getElementById('popover').hidden, modal: !document.getElementById('modal').hidden, err: P.g.lastError,
    playing: P.g.replay ? P.g.playPos < P.g.replay.length : true,
    build: Boolean(p && p.build), ships: P.ctl.activeShips().map(s => s.zone),
    unloaders: P.ctl.activeShips().filter(s => (s.unload || []).length).map(s => s.zone),
    loaders: P.ctl.activeShips().filter(s => (s.load || []).length).map(s => s.zone),
    notes: [...document.querySelectorAll('.ship-note')].filter(t => t.textContent).length }; })()"""


def play_game(c, url, seats, rules, seed, speed, rnd, shots, tag, map_file='maps/gen-1-42.json'):
    """seats: list of 'human' or AI specs. Returns stats."""
    c.call('Page.navigate', url=url + '/viewer/play.html')
    for _ in range(100):
        time.sleep(0.1)
        try:
            if c.js("document.querySelectorAll('.seat-row').length") >= 2:
                break
        except RuntimeError:
            pass
    c.js(f"""(() => {{
      const m = document.getElementById('f-map'); m.value = {json.dumps(map_file)}; m.dispatchEvent(new Event('change'));
      const ps = document.getElementById('f-players'); ps.value = {len(seats)}; ps.dispatchEvent(new Event('change'));
      const seats = {json.dumps(seats)};
      seats.forEach((t, i) => {{
        const s = document.querySelectorAll('.seat-row')[i].querySelector('.seat-type');
        s.value = t === 'human' ? 'human' : 'ai'; s.dispatchEvent(new Event('change'));
      }});
      seats.forEach((t, i) => {{ if (t !== 'human') {{
        const sp = document.querySelectorAll('.seat-row')[i].querySelector('.spec'); sp.value = t; sp.dispatchEvent(new Event('input')); }} }});
      document.getElementById('f-seed').value = '{seed}';
      document.getElementById('f-rules').value = {json.dumps(json.dumps(rules))};
      const sp = document.querySelector('[data-act=speed]'); sp.value = '{speed}'; sp.dispatchEvent(new Event('change'));
    }})()""")
    time.sleep(0.3)
    c.js("document.getElementById('f-start').click()")
    click_js = """((sel, shift) => { const e = document.querySelector(sel); if (!e) return false;
      const r = e.getBoundingClientRect();
      e.dispatchEvent(new MouseEvent('click', {bubbles: true, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2, shiftKey: shift}));
      return true; })"""
    click = lambda sel, shift=False: c.js(f"{click_js}({json.dumps(sel)}, {'true' if shift else 'false'})")

    def btn(container, *texts):
        return c.js(f"""(() => {{ const b = [...document.querySelectorAll({json.dumps(container)} + ' button')]
          .find(b => {json.dumps(list(texts))}.some(t => b.textContent.startsWith(t)) && !b.disabled);
          if (!b) return false; b.click(); return true; }})()""")

    def shot(name):
        if shots and name not in taken:
            taken.add(name)
            c.shot(os.path.join(shots, f'{tag}-{name}.png'))

    taken = set()
    humans = sum(1 for x in seats if x == 'human')
    stats = {'covers': 0, 'actions': 0, 'modes': {}, 'trades': 0, 'saw_playback': False, 'naval': {}, 'notes': 0}

    def naval(kind):
        stats['naval'][kind] = stats['naval'].get(kind, 0) + 1

    def esc():
        for _ in range(4):
            if c.js('window.__play.ctl.ship === null && window.__play.ctl.sea === null'):
                break
            c.js("document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))")

    def ship_turn():
        """Select a ship by clicking its sea (cycling), then a target sea or coast; confirm."""
        # Mostly a ship that can unload, then one that can load, so invasions get finished.
        pool = st['unloaders'] if st['unloaders'] and rnd.random() < 0.8 else st['loaders'] if st['loaders'] and rnd.random() < 0.7 else st['ships']
        z = rnd.choice(pool)
        want = 'unload' if pool is st['unloaders'] else 'load' if pool is st['loaders'] else None
        esc()  # a ship still selected would sail into that sea instead
        for _ in range(12):  # each click selects the next ship in the sea
            click(f'.sea-zone[data-sea="{z}"]')
            ok = c.js(f"""(() => {{ const s = window.__play.ctl.shipInfo(window.__play.ctl.ship);
              return Boolean(s) && ({json.dumps(want)} === null || (s[{json.dumps(want or 'load')}] || []).length > 0); }})()""")
            if ok:
                break
        hl = c.js('window.__play.ctl.highlight()')
        seas, coasts = hl['seas']['targets'], hl['targets']
        sh = c.js('window.__play.ctl.shipInfo(window.__play.ctl.ship)')
        if want and sh and sh.get(want):
            key = 'to' if want == 'unload' else 'from'
            coasts = [x[key] for x in sh[want]]
            seas = []
        shot('ship')
        if seas and (not coasts or rnd.random() < 0.35):
            click(f'.sea-zone[data-sea="{rnd.choice(seas)}"]')
            time.sleep(0.02)
            if c.js("(window.__play.ctl.panel() || {}).kind === 'move'"):
                shot('sea-battle')
                assert btn('#action-bar', 'Sail and attack'), 'no Sail and attack button'
                naval('battle')
            naval('move_ship')
            return
        assert coasts, f'ship with nothing to do: {hl}'
        click(f'.terr[data-id="{rnd.choice(coasts)}"]')
        kind = c.js('window.__play.ctl.panel().kind')
        if kind == 'load':
            shot('load')
            assert btn('#action-bar', 'Load'), 'no Load button'
        elif c.js('Boolean(window.__play.ctl.panel().landing)'):
            shot('landing')
            assert btn('#action-bar', 'Land'), 'no Land button'
            kind = 'landing'
        else:
            assert btn('#action-bar', 'Unload'), 'no Unload button'
        naval(kind)
    idle = 0
    for _ in range(20000):
        try:
            st = c.js(STATE)
        except RuntimeError:  # page not ready yet
            time.sleep(0.1)
            continue
        if st['finished']:
            assert st['error'] is None, st['error']
            break
        if st['playing'] and not st['cover']:
            stats['saw_playback'] = True
        if st['cover']:
            assert st['faces'] == 0, 'card faces visible under the cover'
            assert humans >= 2, 'cover shown with a single human'
            assert st['mode'] != 'setup', 'cover shown during setup'
            stats['covers'] += 1
            shot('cover')
            click('#cover-btn')
            time.sleep(0.05)
            continue
        if not st['ready']:
            idle += 1
            assert idle < 2000, f'stuck: {st}'
            time.sleep(0.03)
            continue
        idle = 0
        assert st['faces'] == st['hand'], f"revealed hand shows {st['faces']} of {st['hand']} cards"
        assert not st['err'], f"rejected: {st['err']}"
        m = st['mode']
        stats['modes'][m] = stats['modes'].get(m, 0) + 1
        # Attitudes panel (difficulty defaults to Normal): one row per living AI that plays by
        # attitudes, per living human. Largest count seen, since the AI may win before the end.
        stats['attitude_rows'] = max(stats.get('attitude_rows', 0), c.js("document.getElementById('attitude-panel').hidden ? 0 : document.querySelectorAll('#attitude-panel .att-row').length"))
        if st['hand'] >= 3:
            shot('hand')
        if st['notes']:
            stats['notes'] += 1
        if st['sets'] and (m == 'trade' or rnd.random() < 0.6):
            shot('trade')
            assert btn('#trade-sets', '♟', '♞', '✸', '★'), 'no trade button'
            stats['trades'] += 1
        elif m == 'occupy':
            assert st['modal'], 'occupy dialog missing'
            shot('occupy')
            btn('#modal', 'Move')
        elif m == 'place' and st['build'] and rnd.random() < 0.35:
            z = rnd.choice(st['hl']['seas']['selectable'])
            if z != st['hl']['seas']['selected']:  # a second click would deselect it
                click(f'.sea-zone[data-sea="{z}"]')
            shot('build')
            assert btn('#action-bar', 'Build transport' if rnd.random() < 0.5 else 'Build fleet', 'Build'), 'no Build button'
            naval('build')
        elif m == 'attack' and st['ships'] and rnd.random() < 0.5:
            ship_turn()
        elif m in ('setup', 'place'):
            t = rnd.choice(st['hl']['selectable'])
            if m == 'setup' or rnd.random() < 0.3:
                click(f'.terr[data-id="{t}"]', shift=(m == 'place'))
            else:
                click(f'.terr[data-id="{t}"]')
                shot('place')
                c.js("(() => { const n = document.querySelector('#action-bar input[type=number]'); n.value = Math.max(1, Math.floor(n.max / 2)); n.dispatchEvent(new Event('change')); })()")
                assert btn('#action-bar', 'Place'), 'no Place button'
        elif m == 'attack':
            if not st['hl']['selectable'] or rnd.random() < 0.15:
                assert btn('#action-bar', 'End attack')
            else:
                esc()  # a selected ship (kept after it sailed) would take the click
                st['hl'] = c.js('window.__play.ctl.highlight()')
                f = rnd.choice(st['hl']['selectable'])
                if f != st['hl']['selected']:
                    click(f'.terr[data-id="{f}"]')
                tg = c.js('window.__play.ctl.highlight().targets')
                click(f'.terr[data-id="{rnd.choice(tg)}"]')
                time.sleep(0.03)
                assert c.js("!document.getElementById('popover').hidden"), 'attack popover missing'
                shot('attack')
                assert btn('#popover', 'Blitz') if rnd.random() < 0.5 else btn('#popover', 'Roll')
        elif m == 'fortify':
            if not st['hl']['selectable'] or rnd.random() < 0.5:
                assert btn('#action-bar', 'End turn')
            else:
                f = rnd.choice(st['hl']['selectable'])
                if f != st['hl']['selected']:
                    click(f'.terr[data-id="{f}"]')
                tg = c.js('window.__play.ctl.highlight().targets')
                click(f'.terr[data-id="{rnd.choice(tg)}"]')
                shot('fortify')
                assert btn('#action-bar', 'Fortify')
        stats['actions'] += 1
        for _ in range(500):
            if not c.js('window.__play.g.busy'):
                break
            time.sleep(0.02)
    for _ in range(300):  # the last AI moves may still be playing back
        if c.js("!document.getElementById('end-screen').hidden"):
            break
        time.sleep(0.1)
    assert c.js("!document.getElementById('end-screen').hidden"), 'no end screen'
    shot('end')
    stats['end'] = c.js("document.getElementById('end-title').textContent")
    stats['replay'] = c.js("document.getElementById('end-replay').getAttribute('href')")
    stats.setdefault('attitude_rows', 0)
    return stats


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--url', default='http://localhost:8077')
    ap.add_argument('--shots', help='write screenshots here')
    ap.add_argument('--cdp-port', type=int, default=9333)
    ap.add_argument('--only', help='play only the games whose tag starts with this (e.g. naval)')
    a = ap.parse_args()
    if a.shots:
        os.makedirs(a.shots, exist_ok=True)
    profile = tempfile.mkdtemp(prefix='play-ui-')
    c = CDP(a.cdp_port, profile)
    rnd = random.Random(1)
    games = [
        ('hotseat', ['human', 'human', 'greedy'], {'max_rounds': 25}, 4, 0),
        ('cards', ['human', 'human', 'passive'], {'max_rounds': 40, 'card_bonus': 'fixed'}, 6, 0),
        ('setup2', ['human', 'human', 'greedy'], {'max_rounds': 8, 'setup': 'deal_and_place'}, 3, 0),
        ('playback', ['human', 'aggressive', 'random'], {'max_rounds': 12, 'setup': 'deal_and_place'}, 2, 150),
        ('naval', ['human', 'human', 'random'], {'max_rounds': 25}, 3, 0, 'maps/twin-seas-naval.json'),
        ('naval-playback', ['human', 'greedy', 'greedy', 'wolf'], {'max_rounds': 20, 'setup': 'deal_regions'}, 5, 150, 'maps/archipelago-8x5-1.json'),
    ]
    ok = True
    try:
        for tag, seats, rules, seed, speed, *rest in games:
            if a.only and not tag.startswith(a.only):
                continue
            s = play_game(c, a.url, seats, rules, seed, speed, rnd, a.shots, tag, *rest)
            print(f'{tag}: {s}')
            if tag.startswith('naval'):
                assert s['notes'] > 0, 'no ship notes on the map'
                got = s['naval']
                assert all(got.get(k, 0) > 0 for k in ('build', 'load', 'move_ship')), f'{tag}: naval actions {got}'
                assert got.get('unload', 0) + got.get('landing', 0) > 0, f'{tag}: never unloaded or landed: {got}'

            if tag == 'setup2' and not s['attitude_rows']:
                ok = False
                print('setup2: no attitude rows shown')
        errs = c.errors()
        if errs:
            ok = False
            print('console errors:', errs[:5])
    finally:
        c.close()
        shutil.rmtree(profile, ignore_errors=True)
    sys.exit(0 if ok else 1)


if __name__ == '__main__':
    main()
