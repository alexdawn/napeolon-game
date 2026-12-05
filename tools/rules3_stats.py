#!/usr/bin/env python3
"""Rules round 3 statistics over Europe logs (docs/notes.md, "Europe 1805: rules round 3").

Per game: offers made, countered, counters accepted (and who countered whom: AI responders
only, as every seat is an AI here); standing access: stays, overstays by whose unrest
(host or guest), access lost with a choice, guests leaving vs staying regardless (won/lost),
expulsions; marshals: killed / captured / lost at sea, rookies appointed, victories and
levels spent, by nation; the mean place score per nation with its standard error (from the
per-game scores) and game length.

Usage: tools/rules3_stats.py LOGDIR [--out FILE]
"""
import argparse
import glob
import json
import math
import os
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from logio import open_log  # noqa: E402


def mean_se(xs):
    n = len(xs)
    if n == 0:
        return 0.0, 0.0
    m = sum(xs) / n
    if n < 2:
        return m, 0.0
    var = sum((x - m) ** 2 for x in xs) / (n - 1)
    return m, math.sqrt(var / n)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("logdir")
    ap.add_argument("--out")
    a = ap.parse_args()
    files = sorted(glob.glob(os.path.join(a.logdir, "*.jsonl*")))
    c = Counter()
    by_nat = defaultdict(Counter)
    scores = defaultdict(list)
    scores_agent = defaultdict(list)
    rounds, limit = [], 0
    names, minor, agents = [], [], []
    games = 0
    for f in files:
        with open_log(f) as fh:
            for line in fh:
                d = json.loads(line)
                t = d.get("type")
                if t == "header":
                    agents = [p.get("name", p.get("agent", "?")).split("#")[0] for p in d.get("players", [])]
                elif t == "setup":
                    names = [n["name"] for n in d.get("nations", [])]
                    minor = [bool(n.get("minor")) for n in d.get("nations", [])]
                    games += 1
                elif t == "action":
                    for e in d.get("events", []):
                        k = e["kind"]
                        nm = names[e["player"]] if "player" in e and e["player"] < len(names) else "?"
                        if k == "offer_made":
                            c["offers"] += 1
                        elif k == "offer_countered":
                            c["counters"] += 1
                            c["counter_pay"] += e.get("payment", 0)
                        elif k == "offer_answered":
                            if e.get("counter"):
                                c["counter_answered"] += 1
                                c["counter_accepted"] += bool(e["accepted"])
                            else:
                                c["offer_accepted"] += bool(e["accepted"])
                        elif k == "army_moved" or k == "army_expelled":
                            if k == "army_expelled":
                                c["expelled"] += 1
                        elif k == "overstay":
                            c["overstay"] += 1
                            c["overstay_host" if e.get("host_unrest") else "overstay_guest"] += 1
                            c["overstay_unrest"] += e.get("unrest", 0)
                            if e.get("beta"):
                                c["overstay_beta"] += 1
                            by_nat[names[e["host"]]]["hosted_overstay"] += 1
                        elif k == "access_lost":
                            c["access_lost"] += 1
                        elif k == "stayed_regardless":
                            c["stayed"] += 1
                            c["stayed_won"] += bool(e["won"])
                            by_nat[nm]["stayed"] += 1
                        elif k == "treaty_broken":
                            c["broken"] += 1
                        elif k == "marshal_lost":
                            fate = e.get("fate") or "other"
                            c[f"lost_{fate}"] += 1
                            by_nat[nm][f"lost_{fate}"] += 1
                        elif k == "marshal_lost_at_sea":
                            c["lost_at_sea"] += 1
                        elif k == "marshal_rookie":
                            c["rookies"] += 1
                            by_nat[nm]["rookies"] += 1
                        elif k == "marshal_victory":
                            c["victories"] += 1
                            by_nat[nm]["victories"] += 1
                        elif k == "marshal_level":
                            c["levels"] += 1
                            by_nat[nm]["levels"] += 1
                            if e.get("skill") == "movement":
                                c["move_levels"] += 1
                elif t == "result":
                    r = d.get("result", d)
                    pl = r["placements"]
                    majors = [i for i, m in enumerate(minor) if not m]
                    n = len(majors)
                    for seat in majors:
                        s = (n - 1 - pl.index(seat)) / (n - 1)
                        scores[names[seat]].append(s)
                        if agents:
                            scores_agent[agents[seat]].append(s)
                    rounds.append(r["rounds"])
                    limit += r["reason"] == "turn_limit"
    g = max(games, 1)
    out = [f"games: {games}; turn limit {limit} ({100 * limit / g:.0f}%); rounds mean {sum(rounds) / max(len(rounds), 1):.1f}"]
    out.append("place score per nation (mean ± standard error):")
    for nat in names:
        if nat in scores:
            m, se = mean_se(scores[nat])
            out.append(f"  {nat:10s} {m:.3f} ± {se:.3f}  n={len(scores[nat])}")
    if len(scores_agent) > 1:
        out.append("place score per agent: " + ", ".join(f"{k} {mean_se(v)[0]:.3f} ± {mean_se(v)[1]:.3f}" for k, v in sorted(scores_agent.items())))
    pg = lambda k: c[k] / g  # noqa: E731
    out.append(f"offers per game {pg('offers'):.2f}, accepted outright {pg('offer_accepted'):.2f}; countered {pg('counters'):.2f} "
               f"(payment asked {c['counter_pay'] / max(c['counters'], 1):.1f} per counter), counters accepted {pg('counter_accepted'):.2f}")
    out.append(f"standing access per game: overstays {pg('overstay'):.3f} (host's unrest {pg('overstay_host'):.3f}, guest's {pg('overstay_guest'):.3f}; "
               f"unrest added {pg('overstay_unrest'):.3f}; over the limit {pg('overstay_beta'):.3f}); expelled/left {pg('expelled'):.2f}")
    out.append(f"access ends: decisions {pg('access_lost'):.3f}, stayed regardless {pg('stayed'):.3f} (won {pg('stayed_won'):.3f}); treaties broken {pg('broken'):.3f}")
    out.append(f"marshals per game: killed {pg('lost_killed'):.2f}, captured {pg('lost_captured'):.2f}, lost otherwise {pg('lost_other'):.2f}, "
               f"at sea {pg('lost_at_sea'):.2f}; rookies {pg('rookies'):.2f}; victories {pg('victories'):.2f}, levels spent {pg('levels'):.2f} (movement {pg('move_levels'):.2f})")
    out.append("by nation per game (victories / levels / killed / rookies / stayed regardless / overstays hosted): " + ", ".join(
        f"{nat} {by_nat[nat]['victories'] / g:.1f}/{by_nat[nat]['levels'] / g:.1f}/{by_nat[nat]['lost_killed'] / g:.2f}/{by_nat[nat]['rookies'] / g:.2f}/"
        f"{by_nat[nat]['stayed'] / g:.2f}/{by_nat[nat]['hosted_overstay'] / g:.2f}" for nat in names if nat in scores))
    text = "\n".join(out)
    if a.out:
        open(a.out, "w").write(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
