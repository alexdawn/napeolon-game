"""One line per run: stand-in (row with human= or the 'off' spelling) games, wins, win rate (±se), score, turn limits.
usage: summ.py RUN... (names relative to runs/retune; reads RUN.txt). --all prints every row."""
import sys, re, math, os
os.chdir(os.path.dirname(os.path.abspath(__file__)))
args = [a for a in sys.argv[1:] if a != '--all']
for name in args:
    lines = [l for l in open(f'{name}.txt').read().splitlines() if not l.startswith('resuming')]
    head = lines[0]
    m = re.search(r'(\d+) hit the turn limit', head); tl = int(m.group(1)) if m else 0
    g = re.match(r'(\d+) games', head).group(1)
    rows = []
    for l in lines[2:]:
        parts = l.split()
        if len(parts) < 9 or not parts[1].isdigit(): continue
        rows.append((parts[0], int(parts[1]), int(parts[2]), float(parts[3])))
    if '--all' in sys.argv:
        for lab, n, w, s in rows:
            print(f'{name:28s} {lab:60s} n={n} wins={w} rate={w/n:.3f} score={s:.3f}')
        print(f'{name:28s} turn_limit={tl}/{g}')
        continue
    st = [r for r in rows if 'human=' in r[0] or r[0] == 'greedy:attack_threshold=0.7']
    lab, n, w, s = st[0]
    p = w / n
    print(f'{name:28s} games={n} wins={w} rate={p:.3f}±{math.sqrt(p*(1-p)/n):.3f} score={s:.3f} tl={tl}')
