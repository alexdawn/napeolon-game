# Strategy game AI lab

A Risk-like rules engine and an arena for comparing and tuning AIs. See `plan.md` for goals and direction, and `docs/log-format.md` for the format of maps and game logs.

Needs Rust (`rustup`). The viewer needs only a browser plus `python3` to serve it.

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test --release --workspace                  # all tests
cargo bench -p engine                             # micro-benchmarks
cargo run --release -p arena -- bench             # whole-game throughput

# One logged game (with decision traces):
cargo run --release -p arena -- play --agent greedy --agent aggressive --agent random --seed 1 --out runs/sample/game.jsonl

# Tournament: duplicate format, parallel, across maps:
cargo run --release -p arena -- tournament --map maps/twin-seas.json --map maps/gen-1-42.json \
  --agent greedy --agent 'greedy:attack_threshold=0.8' --agent aggressive --agent random --players 4 --deals 100
# Add --resume to continue an interrupted tournament (same arguments): games already finished
# in <out>/logs are reused (each has a .done record next to its log), the rest are played.

# Procedural map:
cargo run --release -p arena -- mapgen --territories 42 --regions 6 --seed 3 --out maps/gen-3-42.json

# Viewer:
python3 -m http.server 8000   # then open http://localhost:8000/viewer/
```

Layout:
- `crates/engine`: rules, maps, map generator, battle odds, RNG
- `crates/ai`: agent interface and agents
- `crates/arena`: runner, tournaments, CLI
- `viewer/`: replay viewer
- `maps/`: map files
- `runs/`: output (git-ignored)

## Licences

Code is MIT. Map data has its own licences. See `maps/SOURCES.md` for full details:
- `maps/us-states.*`: US Census cartographic boundary files, public domain.
- `maps/gb-historic-counties.*`: Contains OS data © Crown copyright and database right 2015 (Open Government Licence v3).
- `maps/japan-provinces.*`: derived from Miru Lab province data, licensed **CC BY-SA 4.0**. These files must be redistributed under the same licence.
- `maps/europe-napoleonic.*`: Natural Earth 1:10m admin-1 boundaries, public domain.
