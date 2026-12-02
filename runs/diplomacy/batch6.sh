#!/bin/bash
# The new preset (all four options, trade off), 7 greedy and mixed.
cd "$(dirname "$0")/../.."
R=runs/diplomacy/run.sh
$R g preset ''
$R m preset ''
for x in g-preset m-preset m-base g-base; do python3 tools/diplomacy_stats.py runs/diplomacy/$x/logs --out runs/diplomacy/$x/diplomacy.txt > /dev/null; done
