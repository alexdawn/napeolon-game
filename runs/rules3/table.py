#!/usr/bin/env python3
"""One row per run of runs/diplomacy2: TL share, rounds, place score per nation (markdown)."""
import re, sys, glob, os
D = os.path.dirname(os.path.abspath(__file__))
NAT = ["France", "Britain", "Austria", "Prussia", "Russia", "Spain", "Ottomans"]
pats = sys.argv[1:] or ["*"]
print("| run | TL | rounds | " + " | ".join(n[:3] for n in NAT) + " | Ott wins |")
print("|---" * (len(NAT) + 4) + "|")
for pat in pats:
    for d in sorted(glob.glob(os.path.join(D, pat))):
        f = os.path.join(d, "summary.txt")
        if not os.path.isfile(f):
            continue
        s = open(f).read()
        tl = re.search(r"turn limit: \d+/\d+ \((\d+)%\); rounds mean ([\d.]+)", s)
        sc = {m[0]: m[1] for m in re.findall(r"^  (\w+)\s+([\d.]+)\s+n=", s, re.M)}
        ow = re.search(r"Ottomans\s+[\d.]+\s+n=(\d+)\s+wins=(\d+)", s)
        print(f"| {os.path.basename(d)} | {tl[1]}% | {tl[2]} | " + " | ".join(sc.get(n, "-")[1:] if sc.get(n, "-").startswith("0") else sc.get(n, "-") for n in NAT)
              + f" | {int(ow[2])*100//int(ow[1])}% |")
