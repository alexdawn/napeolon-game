#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
for f in g a; do
$R $f defeat ',"nations":{"defeat_reform":true}'
$R $f uprisings ',"nations":{"uprisings":true}'
$R $f decay ',"nations":{"decay":true}'
$R $f subsidies ',"nations":{"subsidies":true}'
done
$R a relations ',"nations":{"relations":"historical"}'
$R a defeat-rel ',"nations":{"defeat_reform":true,"relations":"historical"}'
