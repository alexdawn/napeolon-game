#!/usr/bin/env python3
"""Scenario statistics from game logs (the Europe 1805 scenario; docs/europe.md, phase 1).

Usage: tools/europe_stats.py LOG_DIR_OR_FILES... [--out summary.txt]

Per nation (seat): mean place score ((n-1-place)/(n-1) over the major seats), by agent too;
game length and the turn-limit rate; minor powers: territories attacked, taken by majors,
retaken, goal territories taken, minors eliminated; trade income: per zone, the turns its
starting holder gained it and the turns others did; reforms: share of games and the round;
Britain invaded (a British Isles territory taken). Phase 3: how games end (victory cities,
conquest, turn limit) and who wins by sudden death; final VP per nation; reform attempts and
failures (risky reform); marshals killed and army battles per game.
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


def game(path):
    header = setup = result = None
    owner = None
    g = {"battles_on_minor": 0, "minor_taken": 0, "minor_retaken": 0, "minor_goal": 0, "minor_elim": 0,
         "trade": Counter(), "reforms": [], "reform_fails": [], "britain_invaded": 0, "minor_lost_by": Counter(),
         "killed": 0, "captured": 0, "army_battles": 0}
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
                start_trade = {}
            elif t == "action":
                for e in v["events"]:
                    k = e["kind"]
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
                        if minor[prev] and not minor[p]:
                            g["minor_taken"] += 1
                            g["minor_lost_by"][nations[p]["name"]] += 1
                        if minor[p]:
                            if ter in home[p]:
                                g["minor_retaken"] += 1
                            else:
                                g["minor_goal"] += 1
                        if nations[prev]["name"] == "Britain" and p != prev and ter in home[prev]:
                            g["britain_invaded"] = 1
                        owner[ter] = p
                    elif k == "eliminated" and minor[e["player"]]:
                        g["minor_elim"] += 1
                    elif k == "trade_income":
                        g["trade"][(e["zone"], nations[e["player"]]["name"])] += 1
                    elif k == "reformed":
                        (g["reform_fails"] if e.get("failed") else g["reforms"]).append((e["player"], v["round"]))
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
    g["agents"] = [p["name"].rsplit("#", 1)[0] for p in header["players"]]
    g["result"] = result
    g["zones"] = {z["zone"] for z in setup.get("trade_zones", [])}
    g["setup_ships"] = setup.get("ships", [])
    cities = [c["territory"] for c in setup.get("victory_cities", [])]
    g["vp"] = Counter(owner[c] for c in cities)
    g["has_vp"] = bool(cities)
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
      f"{tot('minor_goal') / G:.2f}, minors eliminated {tot('minor_elim') / G:.1f} (of {len(nations) - n})")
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
    w(f"Britain invaded (a home territory taken): {tot('britain_invaded')}/{G}")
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
