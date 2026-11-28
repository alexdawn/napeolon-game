#!/bin/bash
# Runs the MCTS homogeneous cells with the retuned binary (bin2: Easy mercy 0.55; otherwise
# identical to bin). Finished cells are skipped; an interrupted one resumes.
cd /home/alex/projects/strategy-game-retune
BIN=bin2 ./runs/retune/homog.sh mcts
