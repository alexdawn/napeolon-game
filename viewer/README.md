# Replay viewer

A static web page that replays JSONL game logs written by the engine/arena
(format: [`docs/log-format.md`](../docs/log-format.md), v1). It has no build step, no
dependencies and makes no network requests outside the local server, so it works offline.

## Run

From the repository root:

```sh
python3 -m http.server 8000
# open http://localhost:8000/viewer/
```

The landing page links to the synthetic sample and lists any `*.jsonl` files it finds under
`runs/` (one folder level deep, read from `http.server`'s directory listing). You can also:

- use **Open log…** / **Open map…**, or drop the files anywhere on the page (you can drop a log and a map
  together; a `.json` file holding a `territories` array counts as a map);
- link straight to a game with URL parameters.

ES modules don't load from `file://`, so you need a local server.

### URL parameters

| param | meaning |
|---|---|
| `log` | game log to load |
| `map` | map file (optional) |
| `shapes` | territory shapes file (optional; see below) |
| `#pos=N` | (hash) start at position N; the viewer keeps it updated so you can share links |

Paths resolve **relative to the viewer page** (`/viewer/`), as `fetch` does, so a file under
the repository root takes a `../` prefix:

```
http://localhost:8000/viewer/?log=../runs/sample/game.jsonl
http://localhost:8000/viewer/?log=samples/sample-game.jsonl&map=../maps/twin-seas.json
```

If you give no map, the viewer loads the header's `map_file`, which is relative to the repository
root as the spec says. If that fails too, it lays the territories out on a circle with no edges and
shows a notice.

### Territory shapes

When a map has a shapes file (`maps/<id>.shapes.json`, the "Optional shapes file" format in the
spec), territories are drawn as real shapes, not as nodes and edges. The viewer looks for the file in
this order:

1. the `shapes=` URL parameter;
2. `<map path without .json>.shapes.json` next to the map it loaded;
3. `maps/<map id>.shapes.json` under the repository root.

You can also drop or pick a shapes file together with the map. **Open map…** accepts both files at
once, and a `.json` whose territories carry `paths` counts as a shapes file. With no shapes file, the
node-and-edge drawing is used.

How the shapes map is drawn:

- Each territory is filled in its owner's colour, slightly translucent, using the even-odd fill rule
  for islands and holes.
- Borders between territories are thin, coastlines are medium, and region boundaries are heavy. All
  are worked out from the shared ring edges in `js/shapes.js`.
- Army badges sit at the map's `x`/`y` label points.
- **Sea lanes** (adjacencies whose shapes don't touch) are dashed blue lines. Land adjacency lines are
  hidden, because the shared borders already show them. The **⋯** map button shows every adjacency
  line.
- Trail marks also outline and tint the affected shapes: dashed for placements and attack targets,
  stronger for conquests, blue for moves.
- Hovering a territory shows its name, region (with bonus), owner and armies.
- Path strings and border lines are built once per map (16–44 ms for the three geographic maps).
  Each step afterwards only changes fills for territories whose owner changed.

**Pan and zoom** work on every map: mouse wheel, drag, pinch, double-click (Shift+double-click zooms
out), and the + / − / ⟲ buttons. Badges, labels and trail chips keep a readable screen size as you
zoom. Territory names appear once there is room for them. On phones, one-finger drags scroll the
page until you zoom in.

### Controls

| key | action |
|---|---|
| ← / → | step back / forward one action |
| Shift+← / Shift+→ | jump to the previous / next turn start |
| Home / End | go to the start / end |
| Space | play / pause |

Clicking an action-log row or a point on the chart seeks to it. Playback speed is in actions per
second. Turn on **by turn** to step a whole turn at a time.

### Map trail

The map can show more than the selected action. The toggle above the map (keys **1–4**) picks how much:

| mode | shows |
|---|---|
| **Action** (1) | the selected action only |
| **Turn so far** (2, default) | every step of the current turn up to the selected action |
| **Whole turn** (3) | the whole turn of the selected action, including later steps (drawn fainter and dashed), whatever the slider position |
| **Turn steps** (4) | ←/→, play and the turn buttons move one *finished* turn at a time, and each turn's full trail is drawn |

The trail elements:

- Placements get a glow and a dashed ring, with a `+N` badge.
- Attacks and blitzes are ink arrows. The end and dash pattern show the outcome: a filled head and
  solid line for **conquered** (with a ring on the target), an open head and dashed line for
  **partial** (the defender lost armies, but the attacker stopped rolling), and a bar end and dotted
  line for **repelled** (a blitz that failed, or no defender losses).
- Occupation and fortify moves are blue arrows.

Every mark has a step chip: the action's position in the turn (1, 2, 3…), matching the step badges in
the action log. Long step lists shorten to `first…last`, and the tooltip lists every step. Actions on
the same territories combine: `+3` and `+2` on one territory show as `+5`, and three attacks on one
target show as one arrow labelled `×3 ✓ →4` (the occupation move is merged in). Different marks
between the same pair of territories curve apart. Older steps fade and the current step is drawn
strongest. Turn steps mode fades only lightly, because the turn is complete.

Hovering a mark highlights its rows in the action log. Hovering a log row picks out its mark on the
map, or previews the action in blue if it isn't in the current trail. Clicking a mark seeks to it.
A one-line summary of the turn appears under the map, for example *"Placed 5 (Saltmere +3,
Greyford +2); 1 blitz, 1 conquest (lost 2, killed 3); fortified 6 Kingsreach→Highmoor"*.

The mode is remembered in `localStorage`, and the hash records it (`#pos=575&trail=turn`). A turn is a
run of actions with the same `turn`. All setup placements (turn 0) form one "turn", which draws the
whole setup.

### Decision traces from search agents

A plan node may carry extra scalar fields besides `label`, `detail` and `children`, such as `player`,
`turn`, `visits` or `value`. They show as muted `key=value` text, and an integer `player` becomes a
seat-coloured dot. A chain of single-child nodes, such as an MCTS principal variation spanning several
turns and players, is flattened into a numbered list instead of being nested one level per move.
`stats` show as tiles with thousands separators; `*_us` and `*_ms` values are converted to ms or s.
The chosen candidate is `candidates[0]`, or `decision.chosen` when that is present (spec
clarification). If `candidates[0]` doesn't match the action taken, the viewer falls back to matching
by fields.

A **position** `p` (0..number of actions) means "the state after the first `p` actions". `p = 0` is
the `setup` line. The **selected action** is action `p-1`: it is highlighted on the map, in the log and
in the decision panel.

## Tests

```sh
node --test viewer/test/                  # against viewer/samples/sample-game.jsonl
LOG=runs/sample/game.jsonl node --test viewer/test/    # against any log (MAP=... to override the map)
```

The tests (`node:test`, no dependencies) replay the log and check that:

- armies never go negative;
- `armies[to]` is 0 and `previous_owner` matches before `conquered`, and the owner changes after it;
- territory and army totals, `alive` and card counts match every `turn_end` line;
- snapshot-based random access matches a plain sequential replay;
- the final state agrees with `result`;
- unknown line types, unknown event kinds, invalid JSON and a missing `decision` are tolerated.

All of these pass on the synthetic sample and on the engine's `runs/sample/game.jsonl`.

## Sample generator

`viewer/samples/make-sample.mjs` is a stand-in until real logs exist. It writes a plausible,
internally consistent game for a map using simplified Risk rules: setup placement, reinforcement,
card trades (including forced trades after an elimination), attacks and blitzes, occupation,
fortification, eliminations, `turn_end` lines, `result`, and `decision` objects with candidates,
nested plans and stats. Seat 1 (`mcts#1`) produces MCTS-style traces (a multi-turn principal-variation chain, root
alternatives, and stats for iterations, tree_depth, turns_ahead and so on), so they can be checked
before the real `mcts` agent exists.

```sh
node viewer/samples/make-sample.mjs                       # writes viewer/samples/sample-game.jsonl
node viewer/samples/make-sample.mjs --seed 2 --players 6 --turn-limit 300 --out /tmp/big.jsonl
```

The committed sample was made with `--seed 2`.

## Files

```
viewer/
  index.html          page shell
  css/viewer.css      layout and theme tokens (light/dark through prefers-color-scheme)
  js/log.js           PURE: parseLog, Replay (snapshots and stateAt), applyEvent, describeAction, ...
  js/shapes.js        PURE: ringsToPath, analyzeShapes (land borders vs sea lanes, region/coast lines), shapesPathFor
  js/panzoom.js       pan/zoom controller; pure helpers zoomAt, clampView, screenScale
  js/trail.js         PURE: turnGroups, buildTrail (combine a turn's actions into map marks), summarizeTurn
  js/map.js           SVG map: region halos, edges (cross-region dashed), nodes, and trail marks with step chips
  js/chart.js         hand-rolled SVG line chart of turn_end metrics, with hover tooltip and click-to-seek
  js/timeline.js      slider, step/turn buttons, play/pause, speed, keyboard
  js/panels.js        virtualised action log with filters, decision panel, legends, result banner
  js/colors.js        seat and region colours (CSS variables)
  js/main.js          loading (URL params, pickers, drag and drop) and wiring
  samples/            make-sample.mjs and sample-game.jsonl
  test/state.test.mjs node tests for log.js
  test/shapes.test.mjs node tests for shapes.js and the pan/zoom helpers (toy shapes and the three real maps)
  test/trail.test.mjs node tests for trail.js (grouping, combining, outcomes, emphasis, summaries)
  package.json        only "type": "module" plus convenience scripts; there are no dependencies
```

**Performance.** `Replay` stores a full snapshot every 64 actions. `stateAt(p)` steps forward from
the cached position when it can, and otherwise from the nearest snapshot, so a random seek costs
at most 63 action applications. On a 2,400-action game, parsing takes about 8 ms, building the
replay about 3 ms, and 20,000 random seeks about 55 ms (Node 18). The action log is virtualised, and
row text is built only when a row is drawn.

## Spec notes (docs/log-format.md was not changed)

The spec's **Clarifications** section has settled most of the earlier questions, and the viewer
follows it:

- `turn_started` rides on the action that ended the previous turn.
- A forced occupation's `moved` event sits inside the attack action.
- `cards_taken` is a count.
- Hand order is defined.
- `round` is defined.
- A final `turn_end` is written after the game-ending action.
- The chosen candidate is `candidates[0]` or `decision.chosen`.
- `income` is 0 for eliminated players.

What is still open:

1. **Plan node fields** (`player`, `turn`, `visits`, `value`) are now documented. The viewer shows them,
   and also takes the seat from MCTS labels such as `T12 P0: …` to draw a seat dot.
2. **`setup.phase`.** Under `deal_and_random_place` the engine writes `"reinforce"`, while the spec
   example shows `setup_place`. A sentence would help.
3. **No state after each action** (current player and phase). The status line uses the acting player
   and phase of the selected action.
4. **Seat ids** are assumed to be `0..n-1`.
5. **URL parameter paths** (a viewer matter, not the spec's) are relative to the page (`/viewer/`),
   while `map_file` is relative to the repository root.
6. **Attack outcomes** (*conquered*, *repelled*, *partial*) are worked out by the viewer: conquered
   if there is a `conquered` event, otherwise repelled if any roll in the group was a blitz or the
   defender lost nothing, otherwise partial. This is presentation only and needs no spec change.
7. **Map data notes** (found by `analyzeShapes`; not spec issues):
   - US: Arizona/Colorado and New Mexico/Utah touch at the Four Corners point but are not adjacent
     (presumably on purpose).
   - Japan: Musashi–Shimotsuke is listed as adjacent, but the shapes don't touch, so it is drawn as a
     sea lane.

## Known limitations

- More than 8 seats fall back to generated hues, which are not checked for colour-vision safety.
- Corner-only contact between shapes counts as touching, so such adjacencies are drawn as land, not
  sea lanes.
- `python3 -m http.server` sends no cache headers, so after updating the viewer, reload with
  Ctrl+Shift+R in case the browser serves stale modules.
- A connected `fortify` (rules `fortify: "connected"`) is drawn as a straight arrow from source to
  destination, not along the path.
- The whole file is read into memory before parsing (no streaming). Tens of MB is fine; hundreds
  may be slow.
- Playback rebuilds the visible action-log rows on every step. That's fine up to roughly 1000
  actions per second.
- Trail chip widths are estimated from character counts, not measured, so unusual glyphs may fit
  loosely. Chips are not collision-avoided: in very busy turns, arrow labels can overlap territory
  names. The tooltip and the action log are the fallback.
- Hovering a log row doesn't pan the map. If the matching mark is outside the zoomed view, you won't
  see it.
