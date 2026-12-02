#!/bin/bash
# Rarer peace (one quiet flank), breaking only against a front half as strong.
cd "$(dirname "$0")/../.."
R=runs/diplomacy/run.sh
$R g break3 ',"nations":{"breakable":true}'
$R g diplo3 ',"nations":{"diplomacy":true}'
$R g diplo3-r3 ',"nations":{"diplomacy":true,"offer_rounds":3}'
$R g all3 ',"nations":{"subsidies_general":true,"passive_unrest":true,"breakable":true,"diplomacy":true}'
for x in break3 diplo3 diplo3-r3 all3; do python3 tools/diplomacy_stats.py runs/diplomacy/g-$x/logs --out runs/diplomacy/g-$x/diplomacy.txt > /dev/null; done
