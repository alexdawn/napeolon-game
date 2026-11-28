#!/bin/bash
# Europe 1805, round 5a (economy): region bonuses off, province income, city-only recruiting,
# minor turtle mode, cards off, each alone and together (docs/notes.md, "Europe 1805: round 5a").
# Greedy with this branch's defaults (compact_weight=1, attack_threshold=0.7, trade_weight=1).
# Usage: runs/europe5a/run.sh [greedy|mixed|all] [config...]
cd "$(dirname "$0")/../.."
A=${ARENA:-./target-feat/release/arena}
M=maps/europe-naval.json
D=runs/europe5a
G=greedy
post() {
  python3 tools/europe_stats.py $D/$1/logs --out $D/$1/summary.txt > /dev/null
  python3 tools/rescore.py $D/$1/results.csv > $D/$1/rescore.txt
  pigz -f $D/$1/logs/*.jsonl
}
g7() { # name, rules overrides (JSON fields)
  [ -f $D/$1/summary.txt ] && return
  $A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$2}" --agent "$G" --deals 400 --seed 41 --out $D/$1 --logs --no-trace > $D/$1.out 2>&1
  post $1
}
mixed() { # name, rules overrides
  [ -f $D/$1/summary.txt ] && return
  $A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$2}" --agent "$G" --agent wolf --agent 'mcts:eval=learned,iterations=100' --deals 30 --seed 42 --out $D/$1 --logs --no-trace > $D/$1.out 2>&1
  post $1
}
declare -A C
C[base]=''
C[nobonus]=',"region_bonuses":false'
C[prov]=',"region_bonuses":false,"scenario_rules":{"province_income":true}'
C[city]=',"scenario_rules":{"city_recruiting":true}'
C[turtle]=',"scenario_rules":{"minor_turtle":true}'
C[nocards]=',"card_bonus":"none"'
C[econ]=',"region_bonuses":false,"scenario_rules":{"province_income":true,"city_recruiting":true,"minor_turtle":true}'
C[all]=',"region_bonuses":false,"card_bonus":"none","scenario_rules":{"province_income":true,"city_recruiting":true,"minor_turtle":true}'
C[all-unrest]=',"region_bonuses":false,"card_bonus":"none","scenario_rules":{"province_income":true,"city_recruiting":true,"minor_turtle":true,"unrest":true}'
F=',"region_bonuses":false,"scenario_rules":{"province_income":true,"city_recruiting":true,"minor_turtle":true'
C[fort3]=',"scenario_rules":{"minor_turtle":true,"minor_fortress":3}'
C[econ-fort3]="$F"',"minor_fortress":3}'
H=',"region_bonuses":false,"card_bonus":"none","scenario_rules":{"province_income":true,"city_recruiting":true,"home_recruiting":true,"minor_turtle":true,"minor_fortress":3'
C[city1]=',"scenario_rules":{"city_recruiting":true,"away_cost":1}'
C[all-away1]="$H"',"home_recruiting":false,"away_cost":1}'
C[home]=',"scenario_rules":{"city_recruiting":true,"home_recruiting":true}'
C[all-home]="$H"'}'
C[all-home-unrest]="$H"',"unrest":true}'
C[prov-fort3]=',"region_bonuses":false,"scenario_rules":{"province_income":true,"minor_turtle":true,"minor_fortress":3}'
C[prov-nocards-fort3]=',"region_bonuses":false,"card_bonus":"none","scenario_rules":{"province_income":true,"minor_turtle":true,"minor_fortress":3}'
C[all-fort3]="$F"',"minor_fortress":3},"card_bonus":"none"'
C[all-fort6]="$F"',"minor_fortress":6},"card_bonus":"none"'
which=${1:-all}; shift
names=${@:-base nobonus prov city turtle nocards econ all all-unrest}
for n in $names; do
  [ "$which" != mixed ] && g7 g-$n "${C[$n]}"
  [ "$which" != greedy ] && mixed m-$n "${C[$n]}"
done
