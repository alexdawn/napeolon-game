#!/bin/bash
# Task 2: difficulty calibration with the new greedy, exactly as runs/diff (cal.sh, off.sh, final.sh).
# H: greedy neutral, wolf neutral, greedy vengeful (800 games). M: P, greedy, wolf, all neutral
# (384 games for Easy/Normal, 192 otherwise). "off": no attitudes; the stand-in and the second
# greedy get equivalent spellings so their rows stay apart.
source /home/alex/projects/strategy-game-retune/runs/retune/lib.sh
run cal-off-H 50 --agent greedy:attack_threshold=0.7 --agent greedy --agent wolf --agent greedy:loss_cost=0.15
for lv in easy normal hard expert; do
  run cal-$lv-H 50 --agent greedy:human=$lv --agent greedy:personality=neutral --agent wolf:personality=neutral --agent greedy:personality=vengeful
done
run cal-off-M 12 --agent greedy:attack_threshold=0.7 --agent $P --agent greedy --agent wolf
for lv in easy normal; do run cal-$lv-M 24 --agent greedy:human=$lv --agent $P,personality=neutral --agent greedy:personality=neutral --agent wolf:personality=neutral; done
for lv in hard expert; do run cal-$lv-M 12 --agent greedy:human=$lv --agent $P,personality=neutral --agent greedy:personality=neutral --agent wolf:personality=neutral; done
