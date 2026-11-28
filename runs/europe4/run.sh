#!/bin/bash
# Europe 1805, round 4 measurements (docs/notes.md, "Europe 1805: round 4 (game lengths, unrest)"): game lengths
# (sudden-death VP) and domestic unrest, on the `napoleonic-europe` preset (risky reform 90%,
# dead marshals stay dead). Greedy runs with its built-in defaults of this branch, spelled out
# below so a later change of greedy's defaults doesn't change these runs.
# Usage: runs/europe4/run.sh [greedy|mixed|all]
cd "$(dirname "$0")/../.."
A=./target-feat/release/arena
M=maps/europe-naval.json
D=runs/europe4
G='greedy:attack_threshold=0.6,compact_weight=0'
post() {
  python3 tools/europe_stats.py $D/$1/logs --out $D/$1/summary.txt > /dev/null
  python3 tools/rescore.py $D/$1/results.csv > $D/$1/rescore.txt
  pigz -f $D/$1/logs/*.jsonl
}
g7() { # name, rules overrides (JSON fields), [agent]
  [ -f $D/$1/summary.txt ] && return
  $A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$2}" --agent "${3:-$G}" --deals 400 --seed 41 --out $D/$1 --logs --no-trace > $D/$1.out 2>&1
  post $1
}
mixed() { # name, rules overrides, [greedy spec]
  [ -f $D/$1/summary.txt ] && return
  $A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$2}" --agent "${3:-$G}" --agent wolf --agent 'mcts:eval=learned,iterations=100' --deals 30 --seed 42 --out $D/$1 --logs --no-trace > $D/$1.out 2>&1
  post $1
}
U='"scenario_rules":{"unrest":true'
if [ "${1:-all}" != mixed ]; then
  for vp in 7 8 9 10 11; do g7 g-vp$vp ",\"scenario_rules\":{\"victory_vp\":$vp}"; done
  g7 g-total ',"scenario_rules":{"length":"total"}'
  g7 g-middle ''
  g7 g-short ',"scenario_rules":{"length":"short"}'
  g7 g-middle-unrest ",$U}"
  g7 g-short-unrest ",$U,\"length\":\"short\"}"
  g7 g-total-unrest ",$U,\"length\":\"total\"}"
  g7 g-middle-unrest-trade1 ",$U}" "$G,trade_weight=1"
  g7 g-middle-trade1 '' "$G,trade_weight=1"
fi
if [ "${1:-all}" != greedy ]; then
  for vp in 7 8 9 10 11; do mixed m-vp$vp ",\"scenario_rules\":{\"victory_vp\":$vp}"; done
  mixed m-total ',"scenario_rules":{"length":"total"}'
  mixed m-middle ''
  mixed m-short ',"scenario_rules":{"length":"short"}'
  mixed m-middle-unrest ",$U}"
  mixed m-short-unrest ",$U,\"length\":\"short\"}"
fi
