# Balance round (branch `balance`): status

Goal: every major 0.35–0.65 mean place score on `napoleonic-europe` (middle, 9 VP), in 7 greedy and mixed.
Runs: `runs/balance/run.sh FIELD NAME 'RULES'` (g = 7 greedy 600 games seed 71, a = greedy personality=neutral,
m = mixed 60 deals); `python3 runs/balance/table.py` for the table; `tools/conquest_flow.py LOGDIR` for who takes from whom.

## Baseline (master 2d72d20)
| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|
| g-base | 10% | 20.2 | .572 | .723 | .094 | .201 | .474 | .627 | .809 |
| a-base | 13% | 21.4 | .563 | .719 | .086 | .231 | .410 | .644 | .847 |
| m-base (30 deals) | 21% | 23.2 | .513 | .654 | .116 | .356 | .494 | .656 | .711 |

Diagnosis (g-base): Austria eliminated in 94% of games (round 7), Prussia 86% (round 9.6). Rounds 1-5:
Prussia and Austria take 3.7 / 2.6 territories from each other, Russia 4.4 from Prussia, France 2.2-2.6 from both.
Ottomans take 17.9 territories a game from Russia and win 49% of games by sudden death.

## Built (committed)
- `scenario_rules.fortresses` (walls: extra defending infantry, hits first, not reported as losses; data: Alps 3,
  Bohemia/Hungary/Saxony/Silesia/Pomerania 2 home_only), `scenario_rules.income_scale` (points; data x5, towns 2, rest 1, home 2),
  `nations.treaties` (peace pairs through round N), subsidy leader by VP. Tests: crates/engine/tests/balance.rs.
- Variant maps for data experiments: scratchpad variant.py (MAP= env in run.sh).

## Findings so far (600 games, g = plain greedy, a = attitudes)
- 5b on phase 4: defeat reform Aus +.03 Pru +.04; relations (a) Aus +.07, France -.17; subsidies (VP leader) still feed
  Ottomans/Spain, Prussia down; uprisings Bri -.06 Spa +.07; decay ~0.
- fortresses: Pru .20 -> .49, Aus .09 -> .18, Fra -.13, Spa -.10, Ott -.08, TL 10% -> 34%.
- income scale 5: small (Rus +.05, Ott -.03); with forts shortens games (TL 34 -> 20%).

## Steps
- [x] measure 5b options on phase 4
- [x] engine options: fortresses (walls), income scale, treaties
- [x] pairs (table in docs/notes.md, "Europe 1805: balance round")
- [x] preset set; final checks g/a/m (runs/balance/*-final)
- [x] docs (europe.md, notes.md, plan.md, log-format.md)
- [x] test suites (overflow workspace, viewer 78/81 + 3 skipped, godot 12) pass
