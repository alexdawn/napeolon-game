#!/bin/bash
# Task 2 retune sweep: Normal's heuristic side in H, Easy's MCTS mercy in M.
source /home/alex/projects/strategy-game-retune/runs/retune/lib.sh
H() { run sw-$1-H 50 --agent greedy:human=$2 --agent greedy:personality=neutral --agent wolf:personality=neutral --agent greedy:personality=vengeful; }
M() { run sw-$1-M ${3:-24} --agent greedy:human=$2 --agent $P,personality=neutral --agent greedy:personality=neutral --agent wolf:personality=neutral; }
case $1 in
h1)
  H n-l08 normal,h_leader=0.8
  H n-l10 normal,h_leader=1
  H n-r01 normal,h_rest=-0.1
  H n-r01-l08 normal,h_rest=-0.1,h_leader=0.8
  H n-max02 normal,h_max=0.2
  ;;
m1)
  M e-m06 easy,h_mcts=0.6
  M e-m055 easy,h_mcts=0.55
  M n-m10 normal,h_mcts=1
  ;;
esac
