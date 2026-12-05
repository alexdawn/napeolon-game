# Preset round 4 (branch `preset4`): status

Brief: in the `napoleonic-europe` preset infantry attack 2 (support 2 = no artillery bonus),
marshal die on, no Ottoman reform penalty (Russia's kept, Janissary decay kept unless it is now
the problem); measure the full preset (g 600 / m 210, seeds as runs/battles); per-nation
difficulty labels (scenario data `difficulty` + `blurb`, exposed in play/godot options);
long games (max_rounds 100, VP 9 and 8; ~100 greedy, ~63 mixed). No seasons, no default
round-limit/VP change, AI levels frozen. Worktree /home/alex/projects/strategy-game-preset4,
CARGO_TARGET_DIR=target-feat. Don't push or merge.

Runs: `runs/preset4/run.sh FIELD NAME RULES` (g, m, G, M long), batch0 (main baseline,
arena-main + europe-naval-main.json), batch1 (p4 + isolations, arena-p4).

## Steps
- [x] preset: units infantry_attack 2, supported_attack 2, marshal_die (rules.rs)
- [x] map: Ottoman `reform` removed (naval_maps.py, rebuilt europe-naval.json)
- [x] engine: NationDef.difficulty (enum easy/normal/hard/very_hard) + blurb
- [ ] batch0 (g-main, m-main) running
- [ ] batch1
- [ ] stats tool (tools/preset4_stats.py: SE, win rate, VP@30, long-game distribution)
- [ ] difficulty labels in naval_maps.py; expose in play list_maps / session seats / godot options
- [ ] long games (G/M, max_rounds 100, vp 9 and 8)
- [ ] fix tests; docs (europe.md, notes.md, rules-play.md, plan.md); test suites
