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
