#!/usr/bin/env python3
"""Markdown table for runs/rules3: TL share, rounds, place score per nation (mean ± SE), counters,
access-end stays, rookies per game. Usage: runs/rules3/table.py RUN... (e.g. g-base g-r3b)."""
import os, subprocess, sys, re
D = os.path.dirname(os.path.abspath(__file__))
NAT = ["France", "Britain", "Austria", "Prussia", "Russia", "Spain", "Ottomans"]
print("| run | TL | rounds | " + " | ".join(NAT) + " | counters (acc.) | access ends / stayed | killed / rookies |")
print("|---" * (len(NAT) + 6) + "|")
for run in sys.argv[1:]:
    out = subprocess.run([sys.executable, os.path.join(D, "../../tools/rules3_stats.py"), os.path.join(D, run, "logs")],
                         capture_output=True, text=True).stdout
    tl = re.search(r"turn limit \d+ \((\d+)%\); rounds mean ([\d.]+)", out)
    sc = {m[0]: (m[1], m[2]) for m in re.findall(r"^  (\w+)\s+([\d.]+) ± ([\d.]+)", out, re.M)}
    co = re.search(r"countered ([\d.]+) .*counters accepted ([\d.]+)", out)
    ae = re.search(r"decisions ([\d.]+), stayed regardless ([\d.]+)", out)
    mk = re.search(r"killed ([\d.]+),.*rookies ([\d.]+)", out)
    cells = [f"{sc[n][0][1:]} ± {sc[n][1][1:]}" if n in sc else "-" for n in NAT]
    print(f"| {run} | {tl[1]}% | {tl[2]} | " + " | ".join(cells) + f" | {co[1]} ({co[2]}) | {ae[1]} / {ae[2]} | {mk[1]} / {mk[2]} |")
