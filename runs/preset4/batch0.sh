#!/bin/bash
# Baseline: main 1dd471d (the rules3 x battles preset), binary arena-main and map copy.
cd "$(dirname "$0")/../.."
export ARENA=runs/preset4/arena-main MAP=runs/preset4/europe-naval-main.json
R=runs/preset4/run.sh
$R g main '' && $R m main ''
