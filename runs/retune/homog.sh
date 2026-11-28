#!/bin/bash
# Task 3: the human stand-in against homogeneous AI fields (standard setup, fixed cards, 4 players).
# GM = 3 x P (MCTS); GG = 3 x greedy. Personality sets: neutral, vengeful, trusting, opportunist,
# fearful, mixed (vengeful, trusting, opportunist); MCTS skips opportunist (in the greedy
# field it is within noise of neutral). nomercy = the level with h_mcts=0.
source /home/alex/projects/strategy-game-retune/runs/retune/lib.sh
OFF=greedy:attack_threshold=0.7   # the stand-in with attitudes off (same config, own row)
field() { # field KIND PSET -> three --agent args
  local k=$1 ps=$2 a b c
  case $ps in mixed) a=vengeful b=trusting c=opportunist ;; *) a=$ps b=$ps c=$ps ;; esac
  if [ $k = GM ]; then base=$P,; else base=greedy:; fi
  echo "--agent ${base}personality=$a --agent ${base}personality=$b --agent ${base}personality=$c"
}
DG=${DG:-50}   # greedy deals (800 games)
DM=${DM:-24}   # MCTS deals: 384 games; off, Expert and the personality Hard cells get half (192)
case ${1:-all} in
greedy|all)
  run hom-GG-off $DG --agent $OFF --agent greedy --agent greedy --agent greedy
  for ps in neutral vengeful trusting opportunist fearful mixed; do
    for lv in easy normal hard expert; do run hom-GG-$ps-$lv $DG --agent greedy:human=$lv $(field GG $ps); done
  done ;;&
mcts-fixed|mcts|all)   # levels the retune doesn't touch (off, Hard, Expert); win rates near 0, so 192 games
  run hom-GM-off $((DM/2)) --agent $OFF --agent $P --agent $P --agent $P
  run hom-GM-neutral-hard $((DM/2)) --agent greedy:human=hard $(field GM neutral)
  run hom-GM-neutral-expert $((DM/2)) --agent greedy:human=expert $(field GM neutral)
  for ps in vengeful trusting fearful mixed; do run hom-GM-$ps-hard $((DM/2)) --agent greedy:human=hard $(field GM $ps); done ;;&
mcts-tuned|mcts|all)   # Easy and Normal (run after the retune)
  for lv in normal easy; do run hom-GM-neutral-$lv $DM --agent greedy:human=$lv $(field GM neutral); done
  run hom-GM-neutral-easy-nomercy $DM --agent greedy:human=easy,h_mcts=0 $(field GM neutral)
  run hom-GM-neutral-normal-nomercy $((DM/2)) --agent greedy:human=normal,h_mcts=0 $(field GM neutral)
  for ps in vengeful trusting fearful mixed; do run hom-GM-$ps-normal $DM --agent greedy:human=normal $(field GM $ps); done ;;
esac
