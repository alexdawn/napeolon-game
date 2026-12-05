#!/bin/bash
# The new preset (arena-p4: infantry attack 2, marshal die; map without the Ottoman reform
# penalty) and isolations on the main map (Ottoman reform penalty kept).
cd "$(dirname "$0")/../.."
export ARENA=runs/preset4/arena-p4
R=runs/preset4/run.sh
OLD=runs/preset4/europe-naval-main.json
$R g p4 ''
MAP=$OLD $R g p4-ottreform ''
MAP=$OLD $R g inf2only ',"units":{"marshal_die":false}'
MAP=$OLD $R g mdieonly ',"units":{"infantry_attack":1}'
$R g p4-s3 ',"units":{"supported_attack":3}'
$R m p4 ''
MAP=$OLD $R m p4-ottreform ''
