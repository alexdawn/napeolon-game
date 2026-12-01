#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
N='"nations":{"treaties":true,"uprisings":true,"decay":true,"defeat_reform":true,"join_fraction":0.25,"subsidies":true,"relations":"historical"}'
M=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps
MAP=$M/h4.json $R g h4s ",\"scenario_rules\":{\"fortresses\":true,\"income_scale\":5},$N"
MAP=$M/h4.json $R a h4s ",\"scenario_rules\":{\"fortresses\":true,\"income_scale\":5},$N"
MAP=$M/h4.json $R a h4 ",\"scenario_rules\":{\"fortresses\":true},$N"
MAP=$M/h4.json MDEALS=60 $R m h4s ",\"scenario_rules\":{\"fortresses\":true,\"income_scale\":5},$N"
