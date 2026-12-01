#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
F='"scenario_rules":{"fortresses":true}'
M=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps
MAP=$M/c_p2.json $R g c1 ",$F,\"nations\":{\"treaties\":true,\"uprisings\":true,\"decay\":true}"
MAP=$M/c_p2.json $R g c2 ",$F,\"nations\":{\"treaties\":true,\"uprisings\":true,\"decay\":true,\"defeat_reform\":true}"
MAP=$M/c_p1.json $R g c3 ",$F,\"nations\":{\"treaties\":true,\"uprisings\":true,\"decay\":true,\"defeat_reform\":true}"
MAP=$M/c_p2.json $R g c4 ",$F,\"nations\":{\"treaties\":true,\"decay\":true,\"defeat_reform\":true}"
MAP=$M/c_p2a2.json $R g c5 ",$F,\"nations\":{\"treaties\":true,\"uprisings\":true,\"decay\":true,\"defeat_reform\":true}"
