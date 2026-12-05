#!/bin/bash
# Baseline: master (6ac01eb) binary and map.
cd "$(dirname "$0")/../.."
export MAP=runs/rules3/europe-naval-base.json ARENA=runs/rules3/arena-base
R=runs/rules3/run.sh
$R g base '' & $R m base '' & wait
