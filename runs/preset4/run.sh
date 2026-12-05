#!/bin/bash
# Preset round 4 (infantry attack 2, marshal die, no Ottoman reform penalty; difficulty labels;
# long games). docs/notes.md, "Europe 1805: preset round 4".
# Usage: runs/preset4/run.sh FIELD NAME 'RULES-FRAGMENT'
#   FIELD: g (7 greedy, 600 games, seed 71), m (mixed: greedy / wolf / MCTS learned 100, 210
#   games, seed 72) as in runs/battles; G / M: the same fields for long games (DEALS 100 / MDEALS 9
#   = 63 games by default; pass max_rounds in the fragment). RULES-FRAGMENT is appended to the
#   preset object, e.g. ',"max_rounds":100'. ARENA and MAP pick the binary and map.
#   Output: runs/preset4/FIELD-NAME/ (logs gzipped, summary.txt from europe_stats).
cd "$(dirname "$0")/../.."
A=${ARENA:-./target-feat/release/arena}
M=${MAP:-maps/europe-naval.json}
D=runs/preset4
field=$1; name=$2; rules=$3
out=$D/$field-$name
[ -f $out/summary.txt ] && exit 0
case $field in
  g) agents=(--agent greedy); deals=${DEALS:-600}; seed=71 ;;
  m) agents=(--agent greedy --agent wolf --agent 'mcts:eval=learned,iterations=100'); deals=${MDEALS:-30}; seed=72 ;;
  G) agents=(--agent greedy); deals=${DEALS:-100}; seed=71 ;;
  M) agents=(--agent greedy --agent wolf --agent 'mcts:eval=learned,iterations=100'); deals=${MDEALS:-9}; seed=72 ;;
  *) echo "unknown field $field"; exit 1 ;;
esac
$A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$rules}" "${agents[@]}" --deals $deals --seed $seed \
  --out $out --logs --no-trace ${THREADS:+--threads $THREADS} > $out.out 2>&1
echo "$rules" > $out/rules.txt
python3 tools/europe_stats.py $out/logs --out $out/summary.txt > /dev/null
gzip -f $out/logs/*.jsonl
