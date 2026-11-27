#!/usr/bin/env python3
"""One summary row per run from runs/NAME.txt, NAME.units.txt and NAME.mstats.txt (written by
runs/units2.sh): scores, greedy's points and army shares by type, pursuit, battles.

Usage: tools/unit_rows.py NAME...   (run from the repo root)
"""
import re
import sys

print("run | turns | limit | greedy | aggr | wolf | hahn | g pts inf/cav/art % | g army inf/cav/art % | g pursuit hits | aa battles (att wins) | retreats att/def | losses | retreating % (pursuit %)")
for n in sys.argv[1:]:
    sc = {}
    for l in open(f"runs/{n}.txt"):
        f = l.split()
        if len(f) > 4 and f[1] == "360" and re.match(r"^[0-9.]+$", f[3]):
            sc[f[0].split(":")[0] if not f[0].startswith("greedy:raise=false") else "g-inf"] = f[3]
    u = {}
    for l in open(f"runs/{n}.units.txt"):
        f = [x.strip() for x in l.split("|")]
        if f[0].startswith("greedy") and not "raise=false" in f[0]:
            u = f
    ms = open(f"runs/{n}.mstats.txt").read()
    turns = re.search(r"turns (\d+)", ms).group(1)
    lim = re.search(r"turn-limit (\d+%)", ms).group(1)
    aa = re.search(r"army-army ([\d.]+) \((\d+)%", ms)
    ret = re.search(r"retreats/game: attacker ([\d.]+), defender ([\d.]+)", ms)
    loss = re.search(r"combat losses/game (\d+): retreating ([\d.]+)% \(pursuit dice ([\d.]+)%", ms)
    ci, cc, ca = [float(x) for x in u[2].split(":")[1].split("/")] if ":" in u[2] else [float(x) for x in u[2].split("/")]
    tot = ci + cc + ca
    cav, art = float(u[6]), float(u[7])
    pts = f"{100*ci/tot:.0f}/{100*cc/tot:.1f}/{100*ca/tot:.1f}"
    army = f"{100*(1-cav-art):.0f}/{100*cav:.0f}/{100*art:.0f}"
    scores = " | ".join(sc.get(k, "-") for k in ["greedy", "aggressive", "wolf", "hahn"])
    if "g-inf" in sc:
        scores = f"{sc.get('greedy','-')} vs inf-only {sc['g-inf']} | - | - | -"
    print(f"{n} | {turns} | {lim} | {scores} | {pts} | {army} | {u[8]} | {aa.group(1)} ({aa.group(2)}%) | {ret.group(1)}/{ret.group(2)} | {loss.group(1)} | {loss.group(2)} ({loss.group(3)})")
