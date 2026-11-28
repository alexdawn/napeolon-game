# Strategy game AI lab

A Risk-like rules engine and an arena for comparing and tuning AIs. See `plan.md` for goals, direction and next steps, `docs/notes.md` for implementation notes and results, and `docs/log-format.md` for the format of maps and game logs.

Needs Rust (`rustup`). The viewer needs only a browser plus `python3` to serve it.

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test --release --workspace                  # all tests
cargo bench -p engine                             # micro-benchmarks
cargo run --release -p arena -- bench             # whole-game throughput

# One logged game (with decision traces):
cargo run --release -p arena -- play --agent greedy --agent wolf --agent greedy --seed 1 --out runs/sample/game.jsonl

# Tournament: duplicate format, parallel, across maps. The standard setup (docs/notes.md,
# "Standard analysis setup"): the four usual maps, fixed cards, field greedy + wolf + MCTS:
cargo run --release -p arena -- tournament --map maps/twin-seas.json --map maps/gen-1-42.json \
  --map maps/gen-2-42.json --map maps/japan-provinces.json --players 4 --deals 12 \
  --agent greedy --agent wolf --agent 'mcts:selection=puct,rollout_policy=greedy,eval=learned' --agent 'greedy:attack_threshold=0.7'
# Rules default to the standard rules: fixed card bonuses. Escalating cards stay available with
# --rules '{"card_bonus":"escalating"}' (any --rules JSON without card_bonus means fixed cards).
# Add --resume to continue an interrupted tournament (same arguments): games already finished
# in <out>/logs are reused (each has a .done record next to its log), the rest are played.

# Fit the learned evaluation (MCTS eval=learned) from logged games:
cargo run --release -p arena -- features runs/*/logs --every 4 --out runs/features
python3 -m venv tools/.venv && tools/.venv/bin/pip install numpy
tools/.venv/bin/python tools/fit_eval.py runs/features --ablate --out runs/features/weights.json
# then use it: --agent 'mcts:eval=learned' (built-in weights) or add eval_file=runs/features/weights.json

# Procedural map:
cargo run --release -p arena -- mapgen --territories 42 --regions 6 --seed 3 --out maps/gen-3-42.json
# Archipelago (islands joined only by sea zones); play it with --rules '{"setup":"deal_regions"}' so
# everyone starts on islands of their own:
cargo run --release -p arena -- mapgen --archipelago --islands 8 --per-island 5 --seed 1 --out maps/archipelago-8x5-1.json
# Asymmetric naval maps (mainland-islands, world-naval, inland-sea, europe-naval):
python3 tools/mapbuild/naval_maps.py --out maps

# Viewer:
python3 -m http.server 8000   # then open http://localhost:8000/viewer/

# Play (humans vs AIs, or several humans hot seat in one browser):
cargo run --release -p play   # then open http://localhost:8077/  (options: --port, --host, --root, --runs)
```

**Playing.** The play server runs the engine and agents and serves the viewer. On the new-game screen, pick a map (naval maps included), the number of players, and for each seat either a human (with a name) or an AI: a preset, or any arena spec such as `greedy:attack_threshold=0.7` (checked by the server as you type). MCTS presets take a think-time cap (`time_ms`) so AI turns stay quick. Pick a difficulty (Easy, Normal by default, Hard, Expert, or Off: how the AIs treat human players, not how well they play; see `docs/attitudes.md`) and a personality per AI seat. Set the seed and the rules (card bonus, fixed by default or escalating; starting armies; fortify; or raw rules JSON). With two or more human seats, a full-screen "Start <name>'s turn" button hides the cards before each human turn (not during setup, when nobody has cards), so several people can share one screen. With one human there is no cover. On your turn, click territories: place (with a count; shift-click places 1), attack (a popover with 1–3 dice or blitz and the odds), occupy (a slider), fortify (a count), trade sets in the card panel, and end the phase with the buttons or `E`. On naval maps, click a highlighted sea in the reinforce phase to build a fleet or transport there; in the attack phase click a sea to select your ships in it (click again for the next one), then a highlighted sea to sail (a sea battle asks first, with the exact odds), or a highlighted coast to load (with a count), unload, or land (with the landing odds). Your ships' moves left and cargo are shown under each sea. Pick "Whole regions dealt" for the archipelago. AI moves play back on the board one at a time (0.7 s each by default, longer for conquests; slow to instant), with what each move did and the AI's one-line explanation; "Skip to my turn" (`S`) shows them at once. Your own moves are never delayed. Games are logged to `runs/human/<timestamp>.jsonl` in the normal log format, and the end screen links to the replay viewer. Known limits are listed in `docs/tasks/human-player.md`.

```sh
# Play-page tests: node tests, plus full games through the browser UI (needs google-chrome)
node --test viewer/test/
cargo run --release -p play -- --port 8077 &
PLAY_URL=http://localhost:8077 node --test viewer/test/play.test.mjs
python3 tools/play_ui_check.py --url http://localhost:8077
```

Layout:
- `crates/engine`: rules, maps, map generator, battle odds, RNG
- `crates/ai`: agent interface and agents
- `crates/arena`: runner, tournaments, CLI
- `crates/play`: local server for human play (`viewer/play.html`)
- `viewer/`: replay viewer and play page
- `maps/`: map files
- `runs/`: output (git-ignored)

## Licences

Code is MIT. Map data has its own licences. See `maps/SOURCES.md` for full details:
- `maps/us-states.*`: US Census cartographic boundary files, public domain.
- `maps/gb-historic-counties.*`: Contains OS data © Crown copyright and database right 2015 (Open Government Licence v3).
- `maps/japan-provinces.*`: derived from Miru Lab province data, licensed **CC BY-SA 4.0**. These files must be redistributed under the same licence.
- `maps/europe-napoleonic.*`: Natural Earth 1:10m admin-1 boundaries, public domain.
