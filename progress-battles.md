# Branch `battles` progress (battle rules round)

Task: infantry attack 2 option, marshal die option, garrison attacks as army battles (on in the
preset unless it breaks), one naval unit type option (squadron). Measure with
`runs/battles/run.sh` (copy of runs/diplomacy2/run.sh; `g` 600 greedy seed 71, `m` 210 mixed seed 72).
Binaries: runs/battles/arena-base (master 4bbccdd). CARGO_TARGET_DIR=target-feat.

## Status
- [x] baseline g/m preset (runs/battles/g-preset, m-preset; equal to diplomacy2 fix4)
- [x] 1 infantry attack 2 (units.infantry_attack/supported_attack; runs g/m-inf2, inf2s3; commit e.g. units: combat values)
- [x] 2 marshal die (units.marshal_die; g/m-mdie, inf2-mdie)
- [~] 3 garrison battles: engine done (battles.garrison, legal list offers blitz only, attack = alias), tests crates/engine/tests/battles.rs, viewer test battles.test.mjs; runs batch2 queued (arena-garr)
- [~] 4 squadrons: engine+agents done (naval.squadrons, squadron_capacity; GameState::carrier/cargo_cap), tests crates/engine/tests/squadrons.rs; runs batch3 (arena-sq) queued
- [x] stats tool tools/battle_stats.py (scores with SE, battles)
- [ ] docs, tests, final runs

## Log
- Greedy field: inf2 cuts TL 44->40% but Ottomans .455->.233 (bad); mdie TL 37%, Ott .297. Mixed inf2 TL 81->59%.
- batch2 (garrison) and batch3 (squadrons) waiting on batch1 to finish (relaunch by hand after a reboot: runs/battles/batchN.sh skip finished runs).
- docs/log-format.md section done. Still to do: decide preset, final runs, docs europe/notes/rules-play/plan, finishing tests.
- Garrison battles adopted in the preset (commit "Preset: garrison battles on"); greedy garrison_odds default on (h2h .597 vs .427).
- Results so far (tools/battle_stats.py): g-garr TL 18% (old greedy), g-garr-go 32%, m-garr 31%, m-garr-go 57% (vs 44/81). sq3: TL same, Britain invaded less (79->65% tried), Channel British 24->44%.
- batch5 (final greedy arena-garr2: garr2, garr2-mdie, garr2-inf2, garr2-sq3, g and m) running; batch3 m-sq3/m-sq2 running.
- godot_check passes (213/240/117 checks).
- All runs done and tabulated (docs/notes.md "Europe 1805: battle rules"); final binary = arena-garr2 games (checked identical). Tests: overflow workspace ok, viewer 81 ok, strategy-godot 22 ok, godot_check ok. plan.md paragraph added. DONE apart from the report.
