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

### Controls

| key | action |
|---|---|
| ← / → | step back / forward one action |
| Shift+← / Shift+→ | jump to the previous / next turn start |
| Home / End | go to the start / end |
| Space | play / pause |

Clicking an action-log row or a point on the chart seeks to it. Playback speed is in actions per
second. Turn on **by turn** to step a whole turn at a time.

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
nested plans and stats.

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
  js/map.js           SVG map: region halos, edges (cross-region dashed), nodes, highlight arrows and rings
  js/chart.js         hand-rolled SVG line chart of turn_end metrics, with hover tooltip and click-to-seek
  js/timeline.js      slider, step/turn buttons, play/pause, speed, keyboard
  js/panels.js        virtualised action log with filters, decision panel, legends, result banner
  js/colors.js        seat and region colours (CSS variables)
  js/main.js          loading (URL params, pickers, drag and drop) and wiring
  samples/            make-sample.mjs and sample-game.jsonl
  test/state.test.mjs node tests for log.js
  package.json        only "type": "module" plus convenience scripts; there are no dependencies
```

**Performance.** `Replay` stores a full snapshot every 64 actions. `stateAt(p)` steps forward from
the cached position when it can, and otherwise from the nearest snapshot, so a random seek costs
at most 63 action applications. On a 2,400-action game, parsing takes about 8 ms, building the
replay about 3 ms, and 20,000 random seeks about 55 ms (Node 18). The action log is virtualised, and
row text is built only when a row is drawn.

## Spec ambiguities (docs/log-format.md was not changed)

These are the things the viewer had to guess, with what the engine's `runs/sample/game.jsonl`
actually does where it shows one:

1. **Which action carries `turn_started`?** The spec lists it as an event, but each event has to
   belong to an action. The engine puts it at the end of the action that ended the previous turn
   (`end_turn`/`fortify`), so that action's `turn` is the old turn while the event's `turn` is the new
   one. The first turn has no `turn_started` because `setup` is not an action. The viewer treats it
   as information only. *Suggestion:* say this in the spec.
2. **Occupation without an `occupy` decision.** When the number of armies to move is forced, the
   engine puts the `moved` event inside the `attack`/`blitz` action, and no `occupy` action follows.
   (The engine log has 122 conquests but only 71 occupy actions.) The spec suggests occupation is
   always its own action. The viewer handles both. *Suggestion:* document that `moved` can follow
   `conquered` in the same action.
3. **`eliminated.cards_taken`** has no stated type. The engine writes a count. The viewer accepts a
   count or a list. *Suggestion:* use a list of card objects, so hands can be fully rebuilt (see 4).
4. **Card hands can't be rebuilt.** `trade_cards.cards` are hand indices, but the hand order is not
   defined, and cards taken on elimination are only counted. The viewer tracks hand *sizes* only,
   and they match `turn_end.cards`. *Suggestion:* define the hand order (for example, the order drawn,
   with taken cards appended), or log the card objects in the action as well.
5. **Is there a `turn_end` after the game-ending action?** The spec doesn't say. The engine writes one
   (52 turns, 52 `turn_end` lines), and so does the sample. The viewer works either way.
6. **`setup.phase`.** The engine's setup has `phase: "reinforce"` (rules `deal_and_random_place`, with
   no `setup_place` decisions). That's allowed, but the spec's example implies `setup_place`. Worth a
   sentence.
7. **`round`** is "the number of times play has passed the first seat". It's unclear what happens once
   seat 0 is eliminated: does the next live seat count as first? The viewer only displays it.
8. **Path bases differ.** `header.map_file` is relative to the repository root, while the viewer's
   URL parameters are relative to the page. The task text says "relative to the repo root", but its
   example `../runs/...` only works relative to `/viewer/`. The viewer follows the page-relative
   reading and documents it above.
9. **Seat ids** are assumed to be `0..n-1`. `header.players[i].seat` is used when present, otherwise
   the index.
10. **The chosen candidate** isn't marked in `decision.candidates`. The viewer highlights the candidate
    whose `action` matches the line's `action` field by field. *Suggestion:* an optional
    `chosen: <index>` field.
11. **`turn_end.income` for eliminated players** isn't specified (0 or omitted). Both work.
12. **There's no state after each action** (current player and phase). The status line shows the
    acting player and phase of the selected action instead.

## Known limitations

- On a phone, the map is drawn small (it fits the viewBox) and has no pan or zoom.
- More than 8 seats fall back to generated hues, which are not checked for colour-vision safety.
- Polygons from the map format are not drawn yet (the spec says "no polygons yet").
- A connected `fortify` (rules `fortify: "connected"`) is drawn as a straight arrow from source to
  destination, not along the path.
- The whole file is read into memory before parsing (no streaming). Tens of MB is fine; hundreds
  may be slow.
- Playback rebuilds the visible action-log rows on every step. That's fine up to roughly 1000
  actions per second.
