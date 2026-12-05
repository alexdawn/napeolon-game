#!/bin/bash
# Europe 1805 battle rules round (docs/notes.md, "Europe 1805: battle rules").
# Usage: runs/battles/run.sh FIELD NAME 'RULES-FRAGMENT'
#   FIELD: g (7 greedy), a (7 greedy with attitudes, personality=neutral), m (mixed:
#   greedy / wolf / MCTS learned 100). RULES-FRAGMENT is appended to the preset object,
#   e.g. ',"nations":{"defeat_reform":true}'. GREEDY overrides the greedy agent spec. Output: runs/battles/FIELD-NAME/summary.txt.
cd "$(dirname "$0")/../.."
A=${ARENA:-./target-feat/release/arena}
M=${MAP:-maps/europe-naval.json}
D=runs/battles
field=$1; name=$2; rules=$3
out=$D/$field-$name
[ -f $out/summary.txt ] && exit 0
case $field in
  g) agents=(--agent ${GREEDY:-greedy}); deals=${DEALS:-600}; seed=71 ;;
  a) agents=(--agent greedy:personality=neutral); deals=${DEALS:-600}; seed=71 ;;
  m) agents=(--agent ${GREEDY:-greedy} --agent wolf --agent 'mcts:eval=learned,iterations=100'); deals=${MDEALS:-30}; seed=72 ;;
  *) echo "unknown field $field"; exit 1 ;;
esac
$A tournament --map $M --rules "{\"preset\":\"napoleonic-europe\"$rules}" "${agents[@]}" --deals $deals --seed $seed \
  --out $out --logs --no-trace > $out.out 2>&1
echo "$rules" > $out/rules.txt
python3 tools/europe_stats.py $out/logs --out $out/summary.txt > /dev/null
python3 tools/landing_stats.py $out/logs --out $out/landings.txt > /dev/null
gzip -f $out/logs/*.jsonl
