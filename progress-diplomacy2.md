# Second diplomacy round (branch `diplomacy2`): status

Spec: the user's brief (long games, AI offer risk, standing access). Runs: `runs/diplomacy2/run.sh FIELD NAME 'RULES'`
(g = 7 greedy 600 games seed 71, m = mixed greedy/wolf/MCTS 30 deals = 210 games seed 72), `tools/longgame_stats.py LOGDIR`.
`runs/diplomacy2/arena-base` = the master binary (97d9014) for the study runs.

## Steps
- [x] Part 1 study runs: preset at 30/45/60 rounds, diplomacy toggles (batch1, batch2)
- [x] tools/longgame_stats.py (conquests per round, treaty coverage, idle armies, VP at round 30, Britain, naval by nation and agent)
- [x] Part 1 fixes (agents): MCTS naval filter, treaty-aware threat/borders/targets — measured (fix1); isolation run batch6 (notreatyaware)
- [x] tried and dropped: late-game peace factor (fix3: no change in game length)
- [x] Part 2: human seats (`Agent::is_human`, `ActContext::humans`), hopeful offers to AIs only — tested; made rarer (fix2: 1 turn in 4, margin 1, gain 2) after fix1 doubled the refused offers
- [x] Part 3: engine, agents, prompt, logs, viewer, Godot text, tests; on in the preset (guest_unrest 1, guest_beta 0.05)
- [x] docs/europe.md, log-format
- [x] final measurements (fix4 = final), notes.md, plan.md, test suites (overflow workspace 26/26, node 78, godot 14)

## Design decisions
- Guest units are counted in `armies[t]` of the host's territory (so the viewer's arithmetic and the
  defence work unchanged); garrison = armies − all armies' units; `army_total` credits guests to their nation.
- Guests defend where they stand (part of the defence, losses first); no standing-rule joins elsewhere.
- A power at peace with a guest can't attack the territory it stands in.
- Needs unit types (typed loss paths only).
- Expulsion: nearest own territory by BFS over land, lowest id on ties; disband if none.
- Overstay check at the end of the guest's turn, no cost when an enemy major of either borders the territory.
- Human seats are an agent flag (`Agent::is_human`), not a rule.
