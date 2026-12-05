#!/bin/bash
# Isolation: final agents (fix4) vs the same without treaty-aware threat/borders/targets.
cd "$(dirname "$0")/../.."
R=runs/diplomacy2/run.sh
ARENA=runs/diplomacy2/arena-fix4 $R g fix4 ''
ARENA=runs/diplomacy2/arena-fix4 $R m fix4 ''
ARENA=runs/diplomacy2/arena-notreatyaware $R m notreatyaware ''
ARENA=runs/diplomacy2/arena-notreatyaware $R g notreatyaware ''
