#!/usr/bin/env python3
"""Rescore tournament results.csv files without trusting turn-limit adjudication.

Usage: tools/rescore.py runs/x/results.csv [...]

Per agent: score (turn-limit games ranked by adjudication, as the arena prints), draw (a
turn-limit game is a draw among its survivors, each getting the mean of the places they span),
decisive (conquest games only), and conquest wins. Same definitions as `arena tournament`.
"""
import csv
import sys
from collections import defaultdict
from math import sqrt


def mse(xs):
    n = len(xs)
    if n == 0:
        return float("nan"), float("nan")
    m = sum(xs) / n
    v = sum((x - m) ** 2 for x in xs) / max(n - 1, 1)
    return m, sqrt(v / n)


for path in sys.argv[1:]:
    rows = list(csv.DictReader(open(path)))
    games = defaultdict(list)
    for r in rows:
        games[r["job"]].append(r)
    acc = defaultdict(lambda: {"score": [], "draw": [], "dec": [], "wins": 0})
    tl = 0
    for job, seats in games.items():
        n = int(seats[0]["players"])
        ps = lambda p: (n - 1 - p) / (n - 1)
        turn_limit = seats[0]["reason"] == "turn_limit"
        tl += turn_limit
        survivors = sum(int(s["final_territories"]) > 0 for s in seats)
        for s in seats:
            p = int(s["placement"])
            a = acc[s["agent"]]
            a["score"].append(ps(p))
            if turn_limit and p < survivors:
                a["draw"].append(sum(ps(q) for q in range(survivors)) / survivors)
            else:
                a["draw"].append(ps(p))
            if not turn_limit:
                a["dec"].append(ps(p))
                a["wins"] += p == 0
    print(f"{path}: {len(games)} games, {tl} turn limit")
    for agent, a in sorted(acc.items(), key=lambda kv: -mse(kv[1]["draw"])[0]):
        s, se = mse(a["score"])
        d, dse = mse(a["draw"])
        dec, _ = mse(a["dec"])
        print(f"  {agent[:70]:70s} score {s:.3f}±{se:.3f}  draw {d:.3f}±{dse:.3f}  decisive {dec:.3f} (n={len(a['dec'])})  wins {a['wins']}")
