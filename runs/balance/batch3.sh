#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
F='"scenario_rules":{"fortresses":true}'
MAP=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps/ottdecay1.json $R g fort-ottdecay1 ",$F,\"nations\":{\"decay\":true}"
MAP=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps/ottdecay2.json $R g fort-ottdecay2 ",$F,\"nations\":{\"decay\":true}"
MAP=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps/balkan.json $R g fort-balkan ",$F,\"nations\":{\"uprisings\":true}"
$R g fort-upr ",$F,\"nations\":{\"uprisings\":true}"
$R g fort-decay ",$F,\"nations\":{\"decay\":true}"
$R g fort-defeat ",$F,\"nations\":{\"defeat_reform\":true}"
$R a fort-rel ",$F,\"nations\":{\"relations\":\"historical\"}"
$R g treaties ',"nations":{"treaties":true}'
$R g fort-treaties ",$F,\"nations\":{\"treaties\":true}"
$R a fort-treaties ",$F,\"nations\":{\"treaties\":true}"
