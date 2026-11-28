#!/bin/bash
# Task 1: new default greedy against the old default (given explicitly) and against wolf, 2 vs 2.
source /home/alex/projects/strategy-game-retune/runs/retune/lib.sh
run h2h-new-old 50 --agent greedy --agent greedy --agent $OLDG --agent $OLDG
run new-wolf 50 --agent greedy --agent greedy --agent wolf --agent wolf
run old-wolf 50 --agent $OLDG --agent $OLDG --agent wolf --agent wolf
