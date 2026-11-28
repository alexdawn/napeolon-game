#!/bin/bash
# Phase 5b sanity runs: 7 x greedy on the napoleonic-europe preset (round 5a economy), each
# nation option alone and all together (docs/notes.md, "Nations (phase 5b): sanity runs").
# Usage: runs/nations/run.sh [names...]   (DEALS=150 by default)
cd "$(dirname "$0")/../.."
A=${ARENA:-./target-feat/release/arena}
M=maps/europe-naval.json
D=runs/nations
N=${DEALS:-150}
declare -A C
C[base]=''
C[uprisings]=',"nations":{"uprisings":true}'
C[decay]=',"nations":{"decay":true}'
C[defeat]=',"nations":{"defeat_reform":true}'
C[relations]=',"nations":{"relations":"historical"}'
C[subsidies]=',"nations":{"subsidies":true}'
C[base-att]=''
C[relations-att]=',"nations":{"relations":"historical"}'
C[all]=',"nations":{"uprisings":true,"decay":true,"defeat_reform":true,"relations":"historical","subsidies":true}'
for n in ${@:-base uprisings decay defeat relations subsidies all base-att relations-att}; do
  [ -f $D/g-$n/summary.txt ] && continue
  G=greedy; [[ $n == *-att ]] && G=greedy:personality=neutral  # attitudes: relations seed beta
  $A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"${C[$n]}}" --agent "$G" --deals $N --seed 51 \
    --out $D/g-$n --logs --no-trace > $D/g-$n.out 2>&1
  python3 tools/europe_stats.py $D/g-$n/logs --out $D/g-$n/summary.txt > /dev/null
  gzip -f $D/g-$n/logs/*.jsonl $D/g-$n.out
done
