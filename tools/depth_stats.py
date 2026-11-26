#!/usr/bin/env python3
"""Average MCTS search-depth stats per agent from traced game logs.

Usage: tools/depth_stats.py runs/x/*.jsonl[.gz]
Reads `action` lines whose `decision.stats.iterations` is present and averages
mean_tree_depth, mean_tree_turns, max_tree_turns, mean_horizon_turns and time_us per agent.
"""
import json
import sys
from collections import defaultdict

from logio import open_log

FIELDS = ["mean_tree_depth", "mean_tree_turns", "max_tree_turns", "mean_horizon_turns", "time_us"]

acc = defaultdict(lambda: defaultdict(float))
count = defaultdict(int)
for path in sys.argv[1:]:
    with open_log(path) as f:
        for line in f:
            d = json.loads(line)
            if d.get("type") != "action":
                continue
            st = (d.get("decision") or {}).get("stats") or {}
            if "iterations" not in st:
                continue
            agent = d["decision"]["agent"].rsplit("#", 1)[0]
            count[agent] += 1
            for k in FIELDS:
                acc[agent][k] += st[k]

print(f"{'agent':<55} {'decisions':>9} " + " ".join(f"{k:>18}" for k in FIELDS))
for agent in sorted(count):
    n = count[agent]
    print(f"{agent:<55} {n:>9} " + " ".join(f"{acc[agent][k] / n:>18.2f}" for k in FIELDS))
