#!/usr/bin/env python3
"""Scenario statistics from game logs (the Europe 1805 scenario; docs/europe.md, phase 1).

Usage: tools/europe_stats.py LOG_DIR_OR_FILES... [--out summary.txt]

Per nation (seat): mean place score ((n-1-place)/(n-1) over the major seats), by agent too;
game length and the turn-limit rate; minor powers: territories attacked, taken by majors,
retaken, goal territories taken, minors eliminated; trade income: per zone, the turns its
starting holder gained it and the turns others did; reforms: share of games and the round;
Britain invaded (a British Isles territory taken). Phase 3: how games end (victory cities,
conquest, turn limit) and who wins by sudden death; final VP per nation; reform attempts and
failures (risky reform); marshals killed and army battles per game. Round 4: domestic unrest
(points paid to appease, revolts, rebel territories, Britain retaking them or the rebels
spreading) and invasions of Britain by major powers (games and territories taken).
"""
import json
import os
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(__file__))
from logio import open_log  # noqa: E402


def files(args):
    for a in args:
        if os.path.isdir(a):
            for root, _, fs in os.walk(a):
                for f in sorted(fs):
                    if f.endswith(".jsonl") or f.endswith(".jsonl.gz"):
                        yield os.path.join(root, f)
        else:
            yield a


ADJ = None


def adjacency():
    """Land adjacency of europe-naval (for border share and spread)."""
    global ADJ
    if ADJ is None:
        m = json.load(open(os.path.join(os.path.dirname(__file__), "..", "maps", "europe-naval.json")))
        ADJ = defaultdict(set)
        for a, b in m["adjacency"]:
            ADJ[a].add(b)
            ADJ[b].add(a)
    return ADJ


def shape(owner, p):
    """(territories, border territories, connected pieces) of player p's land."""
    adj = adjacency()
    mine = [t for t, o in enumerate(owner) if o == p]
    border = sum(1 for t in mine if any(owner[u] != p for u in adj[t]))
    seen, pieces = set(), 0
    for t in mine:
        if t in seen:
            continue
        pieces += 1
        stack = [t]
        seen.add(t)
        while stack:
            u = stack.pop()
            for w in adj[u]:
                if owner[w] == p and w not in seen:
                    seen.add(w)
                    stack.append(w)
    return len(mine), border, pieces


def game(path):
    header = setup = result = None
    owner = None
    last_round = 0
    g = {"battles_on_minor": 0, "minor_taken": 0, "minor_retaken": 0, "minor_goal": 0, "minor_elim": 0,
         "trade": Counter(), "reforms": [], "reform_fails": [], "britain_invaded": 0, "minor_lost_by": Counter(),
         "killed": 0, "captured": 0, "army_battles": 0, "britain_invasions": 0, "appeased": Counter(),
         "revolts": [], "rebels_spread": 0, "rebels_retaken": 0, "rebels_elim_britain": 0, "rebels_lost_to_majors": 0,
         "income": defaultdict(list), "income1": {}, "shape": defaultdict(list), "lost_pool": Counter(),
         "uprising_taken": Counter(), "uprising_worn": Counter(), "uprising_losses": 0, "liberated": Counter(),
         "joined": 0, "subsidy": Counter(), "unlocked": Counter(), "reform_kind": Counter()}
    with open_log(path) as f:
        for line in f:
            v = json.loads(line)
            t = v["type"]
            if t == "header":
                header = v
            elif t == "setup":
                setup = v
                owner = list(v["owner"])
                home = defaultdict(set)
                for ter, o in enumerate(owner):
                    home[o].add(ter)
                nations = v.get("nations") or []
                minor = [bool(n.get("minor")) for n in nations]
                rebels = [bool(n.get("rebels")) for n in nations]
                britain = next((i for i, n in enumerate(nations) if n["name"] == "Britain"), None)
                start_trade = {}
            elif t == "action":
                for e in v["events"]:
                    k = e["kind"]
                    if k == "turn_started":
                        if not minor[e["player"]]:
                            g["income"][e["player"]].append(e["reinforcements"])
                            if e["round"] == 1:
                                g["income1"][e["player"]] = e["reinforcements"]
                        if e["round"] != last_round:
                            # Land shape of every major at the start of each round.
                            last_round = e["round"]
                            for q in range(len(minor)):
                                if not minor[q]:
                                    sh = shape(owner, q)
                                    if sh[0]:
                                        g["shape"][q].append(sh)
                    elif k == "reinforcements_lost":
                        g["lost_pool"][e["player"]] += e["count"]
                    if k == "battle" and owner is not None and minor[owner[e["to"]]]:
                        g["battles_on_minor"] += 1
                    elif k in ("conquered", "landed"):
                        if k == "landed" and not e["conquered"]:
                            if minor[owner[e["to"]]]:
                                g["battles_on_minor"] += 1
                            continue
                        prev, p, ter = e["previous_owner"], e["player"], e["to"]
                        if k == "landed" and minor[prev]:
                            g["battles_on_minor"] += 1
                        if minor[prev] and not rebels[prev] and not minor[p]:
                            g["minor_taken"] += 1
                            g["minor_lost_by"][nations[p]["name"]] += 1
                        if minor[p] and not rebels[p]:
                            if ter in home[p]:
                                g["minor_retaken"] += 1
                            else:
                                g["minor_goal"] += 1
                        # Invaded: a major power takes a British Isles territory (from Britain, or
                        # from rebels holding it); rebels spreading or Britain retaking don't count.
                        if britain is not None and ter in home[britain] and p != britain and not minor[p]:
                            g["britain_invaded"] = 1
                            g["britain_invasions"] += 1
                            if rebels[prev]:
                                g["rebels_lost_to_majors"] += 1
                        if rebels[p] and prev == britain:
                            g["rebels_spread"] += 1
                        if rebels[prev] and p == britain:
                            g["rebels_retaken"] += 1
                        owner[ter] = p
                    elif k == "eliminated" and minor[e["player"]] and not rebels[e["player"]]:
                        g["minor_elim"] += 1
                    elif k == "eliminated" and rebels[e["by"]]:
                        g["rebels_elim_britain"] += 1
                    elif k == "appeased":
                        g["appeased"][e["player"]] += e["amount"]
                    elif k == "revolt":
                        g["revolts"].append((e["player"], v["round"]))
                        owner[e["territory"]] = e["rebels"]
                    elif k == "uprising":
                        # Phase 5b: keyed by (holder, rebels).
                        key = (e["player"], e["rebels"])
                        if e["taken"]:
                            g["uprising_taken"][key] += 1
                            owner[e["territory"]] = e["rebels"]
                        else:
                            g["uprising_worn"][key] += 1
                        g["uprising_losses"] += e["losses"]
                    elif k == "liberated":
                        g["liberated"][e["player"]] += 1
                        g["joined"] += e["joined"]
                        owner[e["territory"]] = e["player"]
                    elif k == "subsidy":
                        g["subsidy"][(e["player"], e["to"])] += e["amount"]
                    elif k == "reform_unlocked":
                        g["unlocked"][(e["player"], e["reason"])] += 1
                    elif k == "trade_income":
                        g["trade"][(e["zone"], nations[e["player"]]["name"])] += 1
                    elif k == "reformed":
                        (g["reform_fails"] if e.get("failed") else g["reforms"]).append((e["player"], v["round"]))
                        if not e.get("failed"):
                            g["reform_kind"][(e["player"], e.get("reform", "standard"))] += 1
                    elif k == "marshal_lost" and e.get("fate") in ("killed", "captured"):
                        g[e["fate"]] += 1
                    elif k == "army_battle":
                        g["army_battles"] += 1
            elif t == "result":
                result = v
    if not (header and setup and result and setup.get("nations")):
        return None
    g["nations"] = [n["name"] for n in setup["nations"]]
    g["minor"] = minor
    g["rebels"] = rebels
    g["agents"] = [p["name"].rsplit("#", 1)[0] for p in header["players"]]
    g["result"] = result
    g["zones"] = {z["zone"] for z in setup.get("trade_zones", [])}
    g["setup_ships"] = setup.get("ships", [])
    cities = [c["territory"] for c in setup.get("victory_cities", [])]
    g["vp"] = Counter(owner[c] for c in cities)
    g["has_vp"] = bool(cities)
    g["unrest_on"] = bool(setup.get("unrest"))
    g["politics_on"] = bool(setup.get("politics"))
    g["rebels_held"] = sum(1 for o in owner if rebels[o])
    g["final_owner"] = list(owner)
    return g


def sea_names():
    try:
        m = json.load(open(os.path.join(os.path.dirname(__file__), "..", "maps", "europe-naval.json")))
        return {z["id"]: z["name"] for z in m["seas"]}
    except OSError:
        return {}


def main():
    args = sys.argv[1:]
    out = None
    if "--out" in args:
        i = args.index("--out")
        out = args[i + 1]
        del args[i : i + 2]
    games = [g for g in (game(p) for p in files(args)) if g]
    lines = []
    w = lines.append
    if not games:
        print("no scenario games")
        return
    nations = games[0]["nations"]
    majors = [i for i, m in enumerate(games[0]["minor"]) if not m]
    n = len(majors)
    w(f"games: {len(games)}")
    tl = sum(g["result"]["reason"] == "turn_limit" for g in games)
    rounds = sorted(g["result"]["rounds"] for g in games)
    w(f"turn limit: {tl}/{len(games)} ({tl / len(games):.0%}); rounds mean {sum(rounds) / len(rounds):.1f}, "
      f"min {rounds[0]}, median {rounds[len(rounds) // 2]}, max {rounds[-1]}")
    reasons = Counter(g["result"]["reason"] for g in games)
    vic = [g for g in games if g["result"]["reason"] == "victory"]
    vic_by = Counter(nations[g["result"]["winner"]] for g in vic)
    vr = [g["result"]["rounds"] for g in vic]
    w("end: " + ", ".join(f"{k} {v} ({v / len(games):.0%})" for k, v in sorted(reasons.items()))
      + (f"; sudden death rounds mean {sum(vr) / len(vr):.1f}, by " + ", ".join(f"{k} {v}" for k, v in vic_by.most_common()) if vic else ""))
    # Place score per nation, and per (nation, agent).
    ps = defaultdict(list)
    psa = defaultdict(list)
    wins = Counter()
    for g in games:
        pl = g["result"]["placements"]
        for seat in majors:
            p = pl.index(seat)
            s = (n - 1 - p) / (n - 1)
            ps[seat].append(s)
            psa[(seat, g["agents"][seat])].append(s)
            wins[seat] += g["result"].get("winner") == seat
    w("nation place score (mean, n games, wins by conquest or sudden death):")
    for seat in majors:
        xs = ps[seat]
        w(f"  {nations[seat]:10s} {sum(xs) / len(xs):.3f}  n={len(xs)}  wins={wins[seat]}")
    agents = sorted({a for (_, a) in psa})
    if len(agents) > 1:
        w("nation x agent place score:")
        w("  " + " " * 10 + "".join(f"{a[:22]:>24s}" for a in agents))
        for seat in majors:
            cells = []
            for a in agents:
                xs = psa.get((seat, a), [])
                cells.append(f"{sum(xs) / len(xs):.3f} (n={len(xs)})" if xs else "-")
            w(f"  {nations[seat]:10s}" + "".join(f"{c:>24s}" for c in cells))
        w("agent place score:")
        for a in agents:
            xs = [x for (s, b), v in psa.items() if b == a for x in v]
            w(f"  {a:40s} {sum(xs) / len(xs):.3f} n={len(xs)}")
    G = len(games)
    tot = lambda k: sum(g[k] for g in games)
    w(f"minors per game: battles on minor territories {tot('battles_on_minor') / G:.1f}, taken by majors "
      f"{tot('minor_taken') / G:.1f}, retaken {tot('minor_retaken') / G:.2f}, goal territories taken "
      f"{tot('minor_goal') / G:.2f}, minors eliminated {tot('minor_elim') / G:.1f} (of {len(nations) - n - sum(games[0]['rebels'])})")
    lost_by = Counter()
    for g in games:
        lost_by.update(g["minor_lost_by"])
    w("minor territories taken, by nation (per game): " + ", ".join(f"{k} {v / G:.1f}" for k, v in lost_by.most_common()))
    # Trade income: turns each zone paid, by gainer.
    trade = Counter()
    for g in games:
        trade.update(g["trade"])
    zones = sorted({z for (z, _) in trade} | set().union(*(g["zones"] for g in games)))
    names = sea_names()
    w("trade income (zone: gainer turns per game):")
    for z in zones:
        parts = [f"{who} {c / G:.1f}" for (zz, who), c in trade.most_common() if zz == z]
        w(f"  {names.get(z, 'zone ' + str(z))}: " + (", ".join(parts) if parts else "never paid"))
    ref = defaultdict(list)
    seats = Counter()
    for g in games:
        for seat in majors:
            seats[(g["nations"][seat], g["agents"][seat])] += 1
        for seat, r in g["reforms"]:
            ref[(g["nations"][seat], g["agents"][seat])].append(r)
    w("reforms (nation, agent: games reformed / games, round mean, max):")
    for (nat, ag), v in sorted(ref.items()):
        w(f"  {nat:9s} {ag[:40]:40s} {len(v)}/{seats[(nat, ag)]}  round {sum(v) / len(v):.1f}  max {max(v)}")
    fails = defaultdict(list)
    for g in games:
        for seat, r in g["reform_fails"]:
            fails[(g["nations"][seat], g["agents"][seat])].append(r)
    if fails:
        w("failed reforms (nation, agent: failures in all games):")
        for (nat, ag), v in sorted(fails.items()):
            w(f"  {nat:9s} {ag[:40]:40s} {len(v)}")
    w(f"Britain invaded (a home territory taken by a major power): {tot('britain_invaded')}/{G} games, "
      f"{tot('britain_invasions') / G:.2f} territories per game")
    if any(g["unrest_on"] for g in games):
        paid = defaultdict(list)
        for g in games:
            for seat in majors:
                if g["appeased"][seat] or g["nations"][seat] == "Britain":
                    paid[(g["nations"][seat], g["agents"][seat])].append(g["appeased"][seat])
        w("domestic unrest: points paid to appease per game (nation, agent: mean, games):")
        for (nat, ag), v in sorted(paid.items()):
            w(f"  {nat:9s} {ag[:40]:40s} {sum(v) / len(v):.1f}  n={len(v)}")
        rv = [r for g in games for _, r in g["revolts"]]
        rg = sum(1 for g in games if g["revolts"])
        w(f"revolts: {len(rv)} in {rg}/{G} games" + (f", round mean {sum(rv) / len(rv):.1f}" if rv else "")
          + f"; rebels spread {tot('rebels_spread') / G:.2f}/game, Britain retakes {tot('rebels_retaken') / G:.2f}/game, "
          f"majors take from rebels {tot('rebels_lost_to_majors') / G:.2f}/game, rebel territories at the end "
          f"{tot('rebels_held') / G:.2f}/game, Britain eliminated by rebels {tot('rebels_elim_britain')}")
    if any(g["politics_on"] for g in games):
        # Nation mechanics (phase 5b).
        def sumc(k):
            c = Counter()
            for g in games:
                c.update(g[k])
            return c
        nm = lambda q: nations[q] if q < len(nations) else str(q)
        ut, uw = sumc("uprising_taken"), sumc("uprising_worn")
        keys = sorted(set(ut) | set(uw), key=lambda k: -(ut[k] + uw[k]))
        w("uprisings per game (holder vs rebels: taken / worn down): " + (", ".join(
            f"{nm(h)} vs {nm(r)} {ut[(h, r)] / G:.2f}/{uw[(h, r)] / G:.2f}" for h, r in keys) or "none")
          + f"; garrison units lost {tot('uprising_losses') / G:.2f}/game")
        lib = sumc("liberated")
        w("liberations per game: " + (", ".join(f"{nm(q)} {c / G:.2f}" for q, c in lib.most_common()) or "none")
          + f"; partisans joining {tot('joined') / G:.2f}/game")
        sub = sumc("subsidy")
        w("subsidies paid per game (payer -> recipient: points): " + (", ".join(
            f"{nm(a)}->{nm(b)} {c / G:.1f}" for (a, b), c in sub.most_common()) or "none"))
        un = sumc("unlocked")
        w("reform after defeat unlocked (games): " + (", ".join(f"{nm(q)} ({r}) {c}" for (q, r), c in sorted(un.items())) or "none"))
        rk = sumc("reform_kind")
        w("reforms made by kind (games): " + (", ".join(f"{nm(q)} {kd} {c}" for (q, kd), c in sorted(rk.items())) or "none"))
    # Minor survival (rebels excluded).
    real_minors = [i for i, m in enumerate(games[0]["minor"]) if m and not games[0]["rebels"][i]]
    alive = Counter()
    for g in games:
        for q in real_minors:
            alive[q] += any(o == q for o in g["final_owner"])
    w(f"minors surviving at the end: {sum(alive.values()) / G:.2f} of {len(real_minors)} per game; by minor: "
      + ", ".join(f"{nations[q]} {alive[q] / G:.0%}" for q in real_minors))
    # Income per turn (turn_started reinforcements, cards excluded) and pools lost.
    def first(q):
        xs = [g["income1"][q] for g in games if q in g["income1"]]
        return f"{sum(xs) / len(xs):.1f}" if xs else "-"
    w("income per turn (mean over the game; round 1, '-' when not logged): " + ", ".join(
        f"{nations[q]} {sum(sum(g['income'][q]) for g in games) / max(1, sum(len(g['income'][q]) for g in games)):.1f} "
        f"({first(q)})" for q in majors))
    lp = Counter()
    for g in games:
        lp.update(g["lost_pool"])
    w("reinforcements lost per game (no room or no city): " + ", ".join(f"{nations[q]} {lp[q] / G:.1f}" for q in majors)
      + f"; minors {sum(lp[q] for q in real_minors) / G:.1f}")
    # Border share (own territories next to someone else's) and spread (land pieces), over
    # every round start, for majors still on the map.
    terr = sum(x[0] for g in games for q in majors for x in g["shape"][q])
    bord = sum(x[1] for g in games for q in majors for x in g["shape"][q])
    pieces = [x[2] for g in games for q in majors for x in g["shape"][q]]
    w(f"shape (majors, every round start): border share {bord / max(1, terr):.2f}, pieces mean {sum(pieces) / max(1, len(pieces)):.2f}; by nation: "
      + ", ".join(f"{nations[q]} {sum(x[1] for g in games for x in g['shape'][q]) / max(1, sum(x[0] for g in games for x in g['shape'][q])):.2f}"
                  for q in majors))
    w(f"marshals per game: killed {tot('killed') / G:.2f}, captured {tot('captured') / G:.2f}; army battles {tot('army_battles') / G:.1f}")
    if games[0]["has_vp"]:
        w("final VP (mean per game): " + ", ".join(f"{nations[s]} {sum(g['vp'][s] for g in games) / G:.2f}" for s in majors))
    text = "\n".join(lines)
    if out:
        with open(out, "w") as f:
            f.write(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
