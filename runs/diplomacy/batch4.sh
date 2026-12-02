#!/bin/bash
# Breaking only by a clearly stronger power, never with a power fighting the leader; trade smaller or off.
cd "$(dirname "$0")/../.."
R=runs/diplomacy/run.sh
export DEALS=300
$R g break4 ',"nations":{"breakable":true}'
$R g diplo4-t1m1 ',"nations":{"diplomacy":true,"trade_income":1,"trade_max":1}'
$R g diplo4-t0 ',"nations":{"diplomacy":true,"trade_income":0}'
$R g pass-subs4 ',"nations":{"subsidies_general":true,"passive_unrest":true}'
for x in break4 diplo4-t1m1 diplo4-t0 pass-subs4; do python3 tools/diplomacy_stats.py runs/diplomacy/g-$x/logs --out runs/diplomacy/g-$x/diplomacy.txt > /dev/null; done
