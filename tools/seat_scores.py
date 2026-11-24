#!/usr/bin/env python3
"""Mean score by seat from a tournament's results.csv (score: 1 for first place down to 0 for
last). Usage: tools/seat_scores.py runs/x/results.csv"""
import csv
import sys
from collections import defaultdict

acc = defaultdict(lambda: [0.0, 0])
for r in csv.DictReader(open(sys.argv[1])):
    n = int(r["players"])
    acc[int(r["seat"])][0] += (n - 1 - int(r["placement"])) / (n - 1)
    acc[int(r["seat"])][1] += 1
print("seat scores: " + "  ".join(f"{k}: {v[0] / v[1]:.3f}" for k, v in sorted(acc.items())))
