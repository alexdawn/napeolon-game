#!/bin/bash
# Part 1 study, rule proposals (master binary): 8 VP sudden death at the middle length.
cd "$(dirname "$0")/../.."
export ARENA=runs/diplomacy2/arena-base
R=runs/diplomacy2/run.sh
$R g vp8 ',"scenario_rules":{"victory_vp":8}'
$R m vp8 ',"scenario_rules":{"victory_vp":8}'
$R m nooffers ',"nations":{"diplomacy":false}'
