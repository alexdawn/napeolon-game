#!/bin/bash
# Europe 1805, phase 4 (naval play under the Napoleonic rules) and the treasury
# (docs/notes.md, "Europe 1805: phase 4 and the treasury").
# Usage: runs/europe6/run.sh name...   (names below; "old-*" use the master build in $OLD)
cd "$(dirname "$0")/../.."
A=${ARENA:-./target-feat/release/arena}
OLD=${OLD:-/tmp/claude-1000/base/target/release/arena}
M=maps/europe-naval.json
D=runs/europe6
N=${DEALS:-150}
NM=${MDEALS:-30}
post() {
  python3 tools/europe_stats.py $D/$1/logs --out $D/$1/summary.txt > /dev/null
  python3 tools/landing_stats.py $D/$1/logs --out $D/$1/landings.txt > /dev/null
  gzip -f $D/$1/logs/*.jsonl
}
run() { # name, arena, agents..., rules overrides last
  local name=$1 bin=$2; shift 2
  local rules=${@: -1}; local agents=("${@:1:$#-1}")
  [ -f $D/$name/summary.txt ] && return
  local deals=$N; [ ${#agents[@]} -gt 2 ] && deals=$NM
  local args=(); for a in "${agents[@]}"; do args+=(--agent "$a"); done
  $bin tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$rules}" "${args[@]}" --deals $deals --seed 61 \
    --out $D/$name --logs --no-trace > $D/$name.out 2>&1
  post $name
}
MIX=(greedy wolf 'mcts:eval=learned,iterations=100')
for n in "$@"; do
  case $n in
    old-g7) run $n $OLD greedy '' ;;
    g7) run $n $A greedy '' ;;
    g7-noplan) run $n $A greedy:invasions=false '' ;;
    g7-penalty) run $n $A greedy ',"naval":{"transport_capacity":3,"landing_first_round":true}' ;;
    g7-treasury) run $n $A greedy ',"treasury":{"enabled":true}' ;;
    old-mixed) run $n $OLD "${MIX[@]}" '' ;;
    mixed) run $n $A "${MIX[@]}" '' ;;
    mixed-treasury) run $n $A "${MIX[@]}" ',"treasury":{"enabled":true}' ;;
  esac
done
