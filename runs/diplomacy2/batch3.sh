#!/bin/bash
# Agent fixes (treaty-aware threat/borders/targets, MCTS naval filter, hopeful offers) without
# and with standing access; then the vp8 proposal (master binary).
cd "$(dirname "$0")/../.."
R=runs/diplomacy2/run.sh
export ARENA=runs/diplomacy2/arena-fix1
$R g fix1 ''
$R m fix1 ''
$R g fix1-stay ',"nations":{"access_stay":true}'
$R m fix1-stay ',"nations":{"access_stay":true}'
export ARENA=runs/diplomacy2/arena-base
$R g vp8 ',"scenario_rules":{"victory_vp":8}'
$R m vp8 ',"scenario_rules":{"victory_vp":8}'
