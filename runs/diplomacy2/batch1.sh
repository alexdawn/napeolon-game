#!/bin/bash
# Part 1 study: the preset at 30/45/60 rounds, and with diplomacy options off (master binary).
cd "$(dirname "$0")/../.."
export ARENA=runs/diplomacy2/arena-base
R=runs/diplomacy2/run.sh
$R g preset ''
$R m preset ''
$R g r60 ',"max_rounds":60'
$R m r60 ',"max_rounds":60'
$R g r45 ',"max_rounds":45'
$R m r45 ',"max_rounds":45'
$R g nooffers ',"nations":{"diplomacy":false}'
$R m nooffers ',"nations":{"diplomacy":false}'
$R g nodipl ',"nations":{"diplomacy":false,"breakable":false,"passive_unrest":false,"subsidies_general":false}'
$R g notreaty ',"nations":{"diplomacy":false,"treaties":false}'
$R g r60-nooffers ',"max_rounds":60,"nations":{"diplomacy":false}'
