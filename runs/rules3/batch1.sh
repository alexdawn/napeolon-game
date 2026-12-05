#!/bin/bash
# The rules3 preset (r3a) and isolation runs: each new option off, level_wins 3.
cd "$(dirname "$0")/../.."
export ARENA=runs/rules3/arena-r3a
R=runs/rules3/run.sh
$R g r3a '' & $R m r3a '' & wait
