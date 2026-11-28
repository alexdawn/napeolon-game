#!/bin/bash
# Runs the Easy/Normal homogeneous MCTS cells after the fixed ones, with the retuned binary (bin2).
cd /home/alex/projects/strategy-game-retune
while pgrep -f "homog.sh mcts-fixed" >/dev/null; do sleep 30; done
BIN=bin2 ./runs/retune/homog.sh mcts-tuned
