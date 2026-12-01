#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
for f in g a; do
$R $f subsidies ',"nations":{"subsidies":true}'
$R $f fort ',"scenario_rules":{"fortresses":true}'
$R $f scale ',"scenario_rules":{"income_scale":5}'
$R $f fort-scale ',"scenario_rules":{"fortresses":true,"income_scale":5}'
done
$R a defeat-rel ',"nations":{"defeat_reform":true,"relations":"historical"}'
