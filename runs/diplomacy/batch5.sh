#!/bin/bash
# Preset candidates: all four options, trade off (income 0) or small (1, one partner); subsidies only by powers without a land war.
cd "$(dirname "$0")/../.."
R=runs/diplomacy/run.sh
export DEALS=300
$R g pass-subs5 ',"nations":{"subsidies_general":true,"passive_unrest":true}'
$R g pre5-t0 ',"nations":{"subsidies_general":true,"passive_unrest":true,"breakable":true,"diplomacy":true,"trade_income":0}'
$R g pre5-t1m1 ',"nations":{"subsidies_general":true,"passive_unrest":true,"breakable":true,"diplomacy":true,"trade_income":1,"trade_max":1}'
for x in pass-subs5 pre5-t0 pre5-t1m1; do python3 tools/diplomacy_stats.py runs/diplomacy/g-$x/logs --out runs/diplomacy/g-$x/diplomacy.txt > /dev/null; done
