#!/bin/bash
# Europe 1805, phase 3 measurements (docs/notes.md, "Europe 1805: phase 3").
# Usage: runs/europe3/run.sh [greedy|mixed|all]
cd "$(dirname "$0")/../.."
A=./target-feat/release/arena
M=maps/europe-naval.json
D=runs/europe3
post() {
  python3 tools/europe_stats.py $D/$1/logs --out $D/$1/summary.txt > /dev/null
  python3 tools/rescore.py $D/$1/results.csv > $D/$1/rescore.txt
  pigz -f $D/$1/logs/*.jsonl
}
g7() { # name, rules overrides (JSON fields), [agent]
  $A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$2}" --agent ${3:-greedy} --deals 400 --seed 41 --out $D/$1 --logs --no-trace > $D/$1.out 2>&1
  post $1
}
mixed() { # name, rules overrides
  $A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$2}" --agent greedy --agent wolf --agent 'mcts:eval=learned,iterations=100' --deals 30 --seed 42 --out $D/$1 --logs --no-trace > $D/$1.out 2>&1
  post $1
}
SR='"scenario_rules":{"victory_vp":9'
if [ "${1:-all}" != mixed ]; then
  g7 g-novp ',"scenario_rules":{"victory_vp":0}'
  g7 g-novp-notrade ',"scenario_rules":{"victory_vp":0}' greedy:trade_weight=0
  g7 g-base ''
  g7 g-notrade '' greedy:trade_weight=0
  g7 g-colonies ",$SR,\"colonies\":true}"
  g7 g-dice1 ',"marshals":{"enabled":true,"battle_dice":1}'
  g7 g-dice2 ',"marshals":{"enabled":true,"battle_dice":2}'
  g7 g-dead ',"marshals":{"enabled":true,"dead_stay_dead":true}'
  g7 g-dice1-dead ',"marshals":{"enabled":true,"battle_dice":1,"dead_stay_dead":true}'
  g7 g-reform50 ",$SR,\"reform_success\":0.5}"
  g7 g-reformx2 ",$SR,\"reform_cost_factor\":2.0}"
  g7 g-tradevp ",$SR,\"trade_vp\":1}"
  g7 g-vp8 ',"scenario_rules":{"victory_vp":8}'
fi
if [ "${1:-all}" != greedy ]; then
  mixed m-base ''
  mixed m-marshals ',"marshals":{"enabled":true,"battle_dice":1,"dead_stay_dead":true}'
  mixed m-colonies ",$SR,\"colonies\":true}"
  mixed m-reform50 ",$SR,\"reform_success\":0.5}"
fi
