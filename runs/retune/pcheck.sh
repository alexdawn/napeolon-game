#!/bin/bash
# Is P weaker, or are its greedy opponents stronger? P (new greedy rollouts/priors) against the
# old greedy (given explicitly) and wolf: compare with runs/diff cal-off-M (P .960 score, 179/192 wins).
source /home/alex/projects/strategy-game-retune/runs/retune/lib.sh
run pcheck-oldfield 12 --agent greedy:compact_weight=0,attack_threshold=0.6,loss_cost=0.15 --agent $P --agent $OLDG --agent wolf
