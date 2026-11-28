# Shared settings for the retune runs (standard setup: 4 maps, 4 players, fixed cards). Source me.
cd /home/alex/projects/strategy-game-retune
MAPS="--map maps/twin-seas.json --map maps/gen-1-42.json --map maps/gen-2-42.json --map maps/japan-provinces.json"
P="mcts:selection=puct,rollout_policy=greedy,eval=learned"
OLDG="greedy:compact_weight=0,attack_threshold=0.6"
THREADS=${THREADS:-15}
# run NAME DEALS agents...   (standard rules = fixed cards; logs gzipped; skips finished runs)
run() { name=$1; deals=$2; shift 2
  if [ -f runs/retune/$name/results.csv ]; then echo "skip $name"; return; fi
  nice -n 19 ./runs/retune/${BIN:-bin}/arena tournament $MAPS --players 4 --threads $THREADS --deals $deals --logs --resume --no-trace --out runs/retune/$name "$@" > runs/retune/$name.txt 2>&1
  pigz -q runs/retune/$name/logs/*.jsonl 2>/dev/null
}
