#!/bin/bash
# One rule at a time on the preset (7 greedy), then all.
cd "$(dirname "$0")/../.."
R=runs/diplomacy/run.sh
$R g subs ',"nations":{"subsidies_general":true}'
$R g passive ',"nations":{"passive_unrest":true}'
$R g break ',"nations":{"breakable":true}'
$R g diplo ',"nations":{"diplomacy":true}'
$R g all ',"nations":{"subsidies_general":true,"passive_unrest":true,"breakable":true,"diplomacy":true}'
for x in subs passive break diplo all; do python3 tools/diplomacy_stats.py runs/diplomacy/g-$x/logs --out runs/diplomacy/g-$x/diplomacy.txt > /dev/null; done
