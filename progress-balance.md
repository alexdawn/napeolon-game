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

## Steps
- [ ] measure 5b options on phase 4
- [ ] engine options: fortresses (walls), income scale
- [ ] pairs
- [ ] final checks, tests, docs
