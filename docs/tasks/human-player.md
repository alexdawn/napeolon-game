# Plan: a human player

Goal: one human plays against 1–5 AI seats in the browser, on any map and rules config the arena supports. The game uses the existing engine and agents unchanged and writes a normal JSONL log, so a game can be replayed in the viewer and used as data. Human-vs-AI logs are the "history-aware opponent" that plan.md says the opponent-model work needs.

## What already exists

| piece | where | reuse |
|---|---|---|
| Stepwise rules: `legal_actions`, `check`, `apply` | `crates/engine/src/game.rs` | as is |
| Agent interface: `act(obs, legal, ctx) -> Decision`, `notify(events)` | `crates/ai/src/lib.rs` | a human is just another `Agent` |
| Game loop that writes JSONL logs | `arena::play_match` | as is, run on a thread |
| Wall-clock budget for interactive play | `Budget::time`, `mcts:time_ms=` | as is |
| Battle odds (`BattleOdds::p_win`, `expected_survivors`) | `crates/engine/src/battle.rs` | shows odds in the attack UI |
| Log parsing and incremental state (`applyAction`, `Replay`) | `viewer/js/log.js` | needs an `append` |
| SVG map with shapes, pan/zoom, owner fills, trail arrows, tooltips | `viewer/js/map.js` | needs a selection/highlight API; `onTerritoryClick` is already wired but does nothing |
| Action log, player legend, chart, result banner | `viewer/js/panels.js`, `chart.js` | as is |

Notes say an MCTS AI turn takes about 0.12 s on average (p90 0.2 s, max 0.7 s) at 500 iterations. So a human waits well under a second per opponent turn, and no streaming or progress bars are needed at first.

## Architecture decision: local server first, WASM later

**Option A: a local Rust server (recommended for the first version).** A new crate `crates/play` is a small HTTP server. It runs the game, serves `viewer/` and `maps/` as static files, and talks JSON to a play page.
- Agents run natively at full speed and can use threads. Nothing needs porting.
- `play_match` and the log writer are reused, so a game log is produced for free.
- Cost: you start a process (`cargo run -p play`) and open localhost. That's fine for a lab tool.

**Option B: engine + AI compiled to WASM in a Web Worker.** Fully static, so it can be hosted or shared.
- Blockers, all small: `std::time::Instant` panics on `wasm32-unknown-unknown` (`crates/ai/src/mcts.rs:500`, fix with the `web-time` crate or a cfg); `std::fs` in `Map::load` and `eval_file` needs a cfg; MCTS must run in a Worker so it doesn't freeze the page; and the build needs `wasm-bindgen`/`wasm-pack` tooling.
- Single-threaded and probably 1.5–3x slower than native.

Design the browser-side **protocol** so it doesn't care about the transport. The play page sends and receives the same messages whether the other end is HTTP (A) or a Worker (B), so B can be added later without touching the UI.

## Backend (`crates/play`)

### The human as an `Agent`

```rust
struct HumanAgent { to_ui: Sender<Prompt>, from_ui: Receiver<Action> }

impl Agent for HumanAgent {
    fn kind(&self) -> &'static str { "human" }
    fn act(&mut self, obs: Observation, legal: &[Action], _: &ActContext) -> Decision {
        loop {
            self.to_ui.send(Prompt::from_state(obs.state, obs.seat, legal));
            let a = self.from_ui.recv();
            if obs.state.check(&a).is_ok() { return Decision::new(a); }
            // otherwise send back an error and prompt again
        }
    }
}
```

The game runs as `play_match(...)` on its own thread, with the `HumanAgent` in the human's seat and a `Write` adapter that forwards each finished log line to the session (and tees it to `runs/human/<timestamp>.jsonl`). **This needs no changes to `arena` or `ai`.** That matters while experiments are running off the main build. `HumanAgent` lives in `crates/play`, not in the `ai` registry, because tournaments must never build one.

Checking each action with `check` inside the loop matters. `play_match` ends the game with `MatchError::Illegal` if an agent returns an illegal action, so a mis-click must not reach it.

### Prompt (server → UI, when it's the human's turn)

The engine's `legal` list is a canonical *subset*: counts are only 1/all, min/mid/max and so on. A UI needs **ranges**, so `Prompt::from_state` works them out from the state:

```jsonc
{ "phase": "attack", "seat": 0, "pool": 0,
  "hand": [{"territory": 12, "symbol": "cavalry"}, ...],   // only the human's own cards
  "trade": {"sets": [[0,1,2]], "forced": false},
  "place":   {"territories": [...], "max": 7},            // reinforce / setup (setup: max = 1)
  "attack":  [{"from": 3, "to": [4, 9], "max_dice": 3}],
  "occupy":  {"from": 3, "to": 4, "min": 3, "max": 11},
  "fortify": [{"from": 3, "to": [5, 6], "max": 4}],
  "can_end": "end_attack" | "end_turn" | null }
```

### HTTP endpoints (`tiny_http`: synchronous, few dependencies, enough for turn-based play)

| endpoint | does |
|---|---|
| `GET /api/options` | map files under `maps/`, `AGENT_KINDS`, and the default rules |
| `POST /api/new` | `{map, seats: ["human", "mcts:time_ms=300", ...], seed?, rules?}` starts a session |
| `POST /api/action` | `{action}`. Blocks until the human's next prompt or game over, then returns `{lines: [...new log lines...], prompt}` |
| `GET /api/state` | every log line so far plus the current prompt (for a page reload) |
| `GET /*` | static files from the repo root (the viewer and maps) |

The response reuses the **existing log-line format** (`action` with `events`, `turn_end`, `result`). The viewer already knows how to apply those lines, so the play page and the replay viewer share all their state code.

### Hidden information

- `CardDrawn` events show the card. Before sending lines to the UI, redact the card in opponents' draws, so the human sees only that a card was drawn. The log file on disk keeps the full data.
- `Observation` gives AIs the whole state, including the human's hand. That is the same "cheat" AIs already have against each other. Leave it for now, but note it. When hidden information is added to `Observation`, the AIs will automatically stop seeing it.

### Later backend extras
- **Resume**: dice come from `RngDice::for_game(seed)` and are used in action order, so replaying a log's actions through the engine rebuilds the exact state. That makes save/resume (and "undo to the start of my turn" for testing) cheap to add.
- **Abort / new game** while the AI is thinking: drop the session and let the thread finish on its own, or give `HumanAgent` a cancel message that panics the game thread cleanly.

## Frontend (viewer additions)

New page `viewer/play.html`. It reuses the map, legend, action log and chart modules, and adds three things:

1. **New-game form**: map, number of seats, which seat is the human, an agent spec per seat (preset drop-downs such as "Easy: greedy", "Hard: mcts puct", plus free text), seed, AI think time.
2. **Interaction controller** (`js/play/controller.js`, a pure state machine with node tests). For each phase, it maps clicks to an action:

| phase | interaction |
|---|---|
| setup place | click an owned territory to place 1 |
| reinforce | card panel: valid sets highlighted, trade required at 5+ cards. Click an owned territory to place; a stepper (default = all remaining; shift-click = 1) sets the count. "Pool: N" is shown |
| attack | click a source (owned, ≥2 armies) and valid targets light up. Click a target to open a popover with **Attack (1–3 dice)**, **Blitz** and **Cancel**, plus the win probability and expected survivors from the odds table. **End attack** button |
| occupy | modal slider from min to max, default max |
| fortify | click a source, then a target among those reachable, then a count slider. **Skip / End turn** button |
| forced trade / place after trade | same panels, other actions disabled |

   Keyboard: Esc cancels a selection, Enter confirms, and E ends the phase.
3. **Live playback of AI turns**: the AI's new lines go into the existing timeline and trail drawing and play at a chosen speed (with **skip**). A "live" flag keeps the view pinned to the latest action. The user can still scrub back through history, and new input is disabled until they return to live.

Changes to the existing viewer code (small and backwards compatible):
- `Replay.append(lines)` in `log.js`, with node tests checking that it matches a full rebuild.
- A selection API in `MapView`: `setInteractive({selectable, selected, targets})`, adding CSS classes for clickable, selected and target territories and a dimmed style for the rest.
- `main.js` is the single wiring file at the moment. Move the parts both pages need (loading the map and shapes, building the namer, setting up the legend) into a shared module.
- Expose the odds table to JS: either `/api/odds?a=&d=`, or a port of the small DP to JS (`p_win` is a short recurrence, and it's needed for the WASM path anyway).

## Milestones

| # | deliverable | size |
|---|---|---|
| M1 | `crates/play`: `HumanAgent`, session thread, `Prompt`, endpoints, redaction, log tee. Test: a scripted "human" that picks random legal actions plays full games over the session API, with no illegal-action errors, and the log replays in the viewer tests | ~1–2 days |
| M2 | Viewer refactor: `Replay.append`, `MapView.setInteractive`, shared loading module. The existing `node --test viewer/test/` still passes | ~1 day |
| M3 | `play.html`: new-game form, controller state machine (with tests), action bar, card hand, count stepper and slider, attack popover with odds | ~2–3 days |
| M4 | Polish: AI playback speed and skip, staged placements with undo before committing, hotkeys, end-of-game screen with a "replay this game" link to the normal viewer, resume from log | ~1–2 days |
| M5 (optional) | WASM build in a Web Worker behind the same protocol, for a static, shareable build | ~2 days |

## Working alongside running experiments

- Do all the work in a separate worktree/branch. It has its own `target/`, so building it doesn't touch the binary the experiments use.
- M1–M4 add a new crate and new viewer files. The only edits to existing code are additive viewer changes; `engine`, `ai` and `arena` aren't modified. If `arena::play_match` is ever refactored into a stepwise `Session`, add a test that the logs are byte-identical, because `--resume` and the `.done` records depend on the log format.
- Build `crates/play` with `-j` limited (or `nice`) so it doesn't take CPU from tournaments.

## Open questions

1. Is local-server-first acceptable, or is a static/WASM build wanted from the start (for example, to share with other people)?
2. Should AIs keep seeing the human's cards, or should hidden hands be added to `Observation` now (which affects all agents and tournaments)?
3. Should the human's games feed the learned-evaluation and opponent-model data, and if so, is a `runs/human/` convention enough?
4. Is one human enough, or is hot-seat play (several human seats, one browser) wanted? It's cheap to add with this design, since every human seat gets its own `HumanAgent`.

## Status (implemented on branch `human-player`)

Decisions taken from the answers to the open questions: a local server (option A, no WASM yet); AIs keep seeing all hands; games are logged to `runs/human/<timestamp>.jsonl`; hot seat is supported (any number of human seats). Follow-up answers: the cover only with 2+ humans and never in setup; AI moves shown live, one at a time with a short delay, with a speed control and "skip to my turn".

### Done

- **M1 `crates/play`** (no changes to `engine`, `ai` or `arena`; std-only, no new dependencies). `prompt.rs` turns the state into ranges (place 1..max, dice 1..max, occupy min..max, fortify 1..max, trade sets with their armies and territory bonus). `session.rs` runs `play_match` on a thread with one `HumanAgent` (and channel) per human seat. Every submitted action is checked with `GameState::check` in the agent, so illegal input never reaches `play_match`; the UI gets the error and the same prompt. Submissions with a stale `prompt_id` or for the wrong seat are refused. Log lines are teed to the file (flushed per line) and kept twice: as written, and redacted for the UI (`card_drawn.card` set to null, `decision` traces cut to their one-line `summary`). `api.rs`/`http.rs`: `GET /api/options`, `POST /api/validate` (agent spec via `AgentSpec::parse` + `build_agent`), `POST /api/validate_rules` (unknown keys rejected), `POST /api/new`, `POST /api/action` (returns once a human is prompted or the game ends), `GET /api/state?session&since[&wait]`, `POST /api/abandon`, plus static files from the repo root (path traversal refused; directory listings so the replay viewer can list `runs/`). Dropping a session ends its game thread cleanly.
- **M2 viewer refactor**: `appendLines`/`emptyLog`/`Replay.append` in `log.js` (node test: incremental equals full rebuild at every position), `MapView.setInteractive({selectable, selected, targets})` and `clientPos`, clicks on shapes, `js/common.js` (map + shapes loading, chart legend), `ActionLog.refresh`. All additive; the replay viewer behaves as before.
- **M3 `viewer/play.html`**: new-game form (map with naval maps marked unsupported, players 2–8, per-seat human name or AI preset + free-text spec validated live, MCTS think time, seed, card bonus / setup / fortify selects and a raw rules-JSON box, cover mode, settings remembered). `js/play/controller.js` is a pure state machine (prompt + clicks -> actions; never builds an action outside the prompt's ranges). Action bar per phase, count controls (stepper, slider, 1/all), attack popover with single-roll outcome odds per dice count and blitz P(win) and expected survivors (`js/play/odds.js`, a port of the engine's DP), occupy dialog, card panel with sets and the territory bonus, keyboard shortcuts.
- **Hot seat** (rule as decided by the user after the first version): the cover exists only to hide hands between people sharing a screen. With two or more human seats, a full-screen "Start <name>'s turn" button in the seat colour appears whenever a new human turn starts. It doesn't appear during setup (nobody has cards yet) and never appears with a single human. The board stays visible behind it (slightly blurred); card faces are not rendered at all until it is clicked (face-down backs, counts only for everyone else). "Hide cards" brings the cover back mid-turn. When AIs play between two humans, their moves play back first, then the cover for the next human appears.
- **AI moves live, paced**: each AI action is shown on the board and held before the next one: 0.7 s by default, 1.4x for conquests and eliminations, 0.6x for placements and occupying, 0.4x for ending a phase, 0.25x for setup placements (`holdTime` in `controller.js`). The speed is selectable: slow 1.5 s, relaxed 1 s, normal 0.7 s, quick 0.4 s, fast 0.15 s, or instant. The action bar shows what the move did ("blitzes X from Y — lost 0, killed 3, conquered") and the AI's one-line `decision.summary`; the server now passes the summary through and still drops candidates and plans. The action list, chart and history slider show only the moves played back so far. "Skip to my turn" (`S`) shows the rest at once. Human moves are never delayed, and input is enabled only after the last AI move has had its time on screen.
- **M4**: AI playback speed (remembered) and Skip to my turn; history slider and steps (input pauses until "Back to live"); end screen with placements and a "Replay this game" link to the replay viewer on the full log; reloading the page resumes the game (while the server runs), with the cover shown again.
- **Naval maps** (branch `human-naval`): sea maps are accepted (the marshal, forage and battle rulesets are still refused by `parse_rules`).
  - *Prompt* (`prompt.rs`): in the reinforce phases `build` lists the seas where a ship can be bought now, with the kinds the pool affords, `fleet_cost`/`transport_cost`, and how many unescorted enemy transports a fleet built there would sink. On every non-setup prompt `ships` lists the seat's ships (kind, sea, cargo/capacity, moves left, loaded this turn); in the attack phase each ship also carries its options, mirroring `GameState::check`: `load` (`from`, any count 1..`max`), `moves` (adjacent seas; for a fleet entering enemy fleets, `battle` with our fleets there after moving in, the enemy fleets, and the exact P(win), P(both wiped out) and expected fleets left of the engine's chained battle, one enemy after another in seat order; `sinks` for enemy transports there), and `unload` (every coast of the sea; enemy ones with `landing`: P(win) and expected survivors from `BattleOdds`, all cargo fighting as a blitz). `all_actions` includes them, so the scripted tests and the "every legal action is in the prompt" check cover naval play.
  - *Redaction* is unchanged: naval events hold no hidden information and reach the UI as written; a test checks that UI lines equal the full lines apart from `decision` and drawn cards.
  - *Page*: sea zones and ship badges are clickable (`MapView` `onSeaClick`, sea highlighting in `setInteractive({..., seas})`). Reinforce: click a highlighted sea, then "Build fleet/transport (cost)". Attack: click a sea to select its ships (again for the next ship; ship buttons in the action bar too), then a highlighted sea to sail (at once; into enemy fleets a "Sail and attack" confirmation with the odds), or a highlighted coast: a load count, "Unload", or "Land" with the landing odds. A coast that is both a load source and an unload target gets a load panel with "Unload here instead". The selected ship stays selected after it moves. Under each sea, the human's own ships show moves left and cargo (`⚓2 ⛵1/2·2`). AI naval moves play back like land moves (sailing and unloading 1x the delay, builds and loads 0.6x, sea battles and landings longer) with the viewer's naval captions. The new-game form no longer marks naval maps unsupported and offers the `deal_regions` setup.
  - *Viewer fix*: `appendLines` now keeps the log's ship index across chunks (before, live play lost ship kinds and the sea of loads/landings for ships built in an earlier chunk, so those trail arrows were missing).
- **Tests**: `cargo test -p play` (prompt ranges equal the rules over random games incl. fixed cards and manual setup; scripted humans play full games through the session API and over HTTP: 1 human vs AIs, 2 humans + AI, humans only; illegal, stale and wrong-seat submissions rejected; every prompt cross-checked against the state rebuilt from the log; log file equals the session's lines; redaction; naval: prompt equals the rules on twin-seas-naval and the archipelago, fleet-battle odds checked against `NavalOdds` and by Monte Carlo through the engine, scripted naval games (1 human vs AIs, 2 humans + 2 AIs on the archipelago) in which the humans build, load, sail and unload). `node --test viewer/test/` (controller, cover rule, odds, presets, append incl. a naval log in chunks, naval controller; with `PLAY_URL` also full games through the controller against the server, two of them naval). `tools/play_ui_check.py` plays six whole games through the DOM in headless Chrome (hot seat, card trades incl. forced, two humans with manual setup, one human with paced playback, a naval hot-seat game on twin-seas-naval and a paced naval game on the archipelago, each with builds, loads, ship moves and unloads or landings through the page) and checks that no card face is ever shown under the cover, that the cover never appears with one human or during setup, and that no action is rejected.

### Known limitations

- **AIs see all hands**, including humans' (as they do against each other): `Observation` has no hidden information yet. During the game the UI redacts card draws and gets only the one-line summary of each AI decision; the log on disk keeps everything.
- **Naval rules quirks the UI follows** (engine unchanged): ships are bought only from the reinforcement pool, so build before placing the last armies (the phase moves on when the pool is empty, and a remainder smaller than a ship's cost must be placed as armies). A transport loads only before it moves and can't unload in the turn it loaded, so every invasion takes at least two turns; it unloads all its cargo at once, which ends its movement. Landings are blitzes with no retreat and no occupy choice. Transports can never enter a sea with enemy fleets, even escorted. A fleet battle fights every enemy in the sea in seat order, to the end. Moves left and "moved" aren't in the log, so the per-ship notes exist only for the human whose turn it is (from the prompt), not during AI playback or in history.
- Sessions live in server memory only: restarting the server loses running games (their logs so far stay on disk). There is no resume from a log yet, although replaying the actions through the engine would make it easy.
- The server has no authentication: it binds to 127.0.0.1 by default.
- The trade value shown for escalating cards is the next trade's value at the time of the prompt.
- No undo and no staged placements (each placement is sent at once).
- If `--runs` points outside the repository, the "Replay this game" link can't reach the log.

### Left / ideas

- Hidden hands in `Observation` (affects all agents and tournaments: a separate decision).
- Naval: per-ship markers on the map (now one badge per owner and sea, ships picked by cycling or from the action bar); multi-step sailing in one click.
- Resume a game from its log after a server restart; undo to the start of the turn.
- WASM build behind the same `api.js` interface (M5).

## Attitudes and difficulty (branch `attitudes`)

Design, parameters and results: docs/attitudes.md.

- **New-game screen:** a Difficulty select (Easy, Normal by default, Hard, Expert, Off; Hard is unbiased: the AIs treat a human as they treat each other, and Expert is biased against humans) and a personality select per AI seat (Random by default, or one of the seven presets). The request gains `difficulty` and `personalities` (one entry per seat, `null` for random; ignored for humans). The server (`crates/play/src/attitudes.rs`) marks human seats with the difficulty's role. It adds `personality=NAME` to AI specs of the kinds that play by attitudes (`greedy`, `wolf`, `hahn`, `mcts`), unless the spec already has attitude keys. A random pick is fixed by the game seed. Seat labels stay the spec as typed; the personality is in the header config. `GET /api/options` lists `personalities` and `difficulties`.
- **Play page:** an Attitudes panel under the player legend. For each AI it shows the attitude toward the human as a label (friendly, warm, neutral, wary, hostile) and the latest reason ("you broke its Westmarch bonus", "you took Kyoto", "you hit greedy#2", "it took Kyoto back from you"), plus "sees you as the leader" when the human's P(win) is well above a fair share. With several humans it groups the rows by human. The replay viewer shows the same panel for every pair (`viewer/js/attitudes.js`).
- **Logs:** each `turn_end` carries `attitudes` (β matrix, P(win), incidents); see docs/log-format.md.
- **Tests:** `cargo test -p play` (`attitudes::tests`), `viewer/test/attitudes.test.mjs`, `viewer/test/play-attitudes.test.mjs` (with `PLAY_URL`: a game under each of the four difficulties, with roles in the header and β toward the human inside the range; for Hard that is the AI's personality range), and `tools/play_ui_check.py` (the one-human game must show attitude rows).
- **Rules default (branch `difficulty`):** the form's card bonus defaults to Fixed, and the server fills missing rules fields from `RulesConfig::standard()` (fixed cards), so a request without `card_bonus` plays fixed cards. Escalating stays an option.
