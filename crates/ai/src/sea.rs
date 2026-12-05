//! Sea-aware board analysis shared by `greedy` and the learned-evaluation features: the
//! amphibious threat to a coast, sea control, and the threat a player's loaded transports
//! project. Everything is zero on maps without seas.
//!
//! - **Amphibious threat** to territory `t` (owned by `p`): the enemy armies that could land on
//!   it. A loaded enemy transport counts its cargo if it can reach one of `t`'s seas within one
//!   turn's moves. Enemy transports that are empty but sit next to their owner's coast with spare
//!   armies count what they could load, discounted by `READY_DISCOUNT`, if they can reach within
//!   two turns (load now, land the turn after). Where `p` has fleets in that sea, the enemy must
//!   first clear them, so the cargo is scaled by the chance the enemy fleets that can reach the
//!   sea win that battle (no fleets that can reach it: blocked). A transport counts once per
//!   coast, through its best sea.
//! - **Sea control** of `p`: over the seas next to `p`'s coasts, the share of fleets in each that
//!   are `p`'s (0 where no fleets are), averaged.
//! - **Projection** of `p`: the enemy coasts `p`'s loaded transports could land on next turn with
//!   P(win) at least `TAKE_P`, the defenders grown by one: the coasts the opponent must now defend
//!   (a fleet in being).

use engine::{BattleOdds, GameState, NavalOdds, PlayerId, SeaId, ShipKind, TerritoryId};
use std::sync::OnceLock;

pub const FAR: u8 = u8::MAX;
/// Weight of the threat from empty transports that could load first (two turns away).
pub const READY_DISCOUNT: f64 = 0.5;
/// P(win) at which a landing counts for projection.
pub const TAKE_P: f64 = 0.5;

fn odds() -> &'static BattleOdds {
    static O: OnceLock<BattleOdds> = OnceLock::new();
    O.get_or_init(|| BattleOdds::new(80))
}

fn fleet_odds_half() -> &'static NavalOdds {
    static O: OnceLock<NavalOdds> = OnceLock::new();
    O.get_or_init(|| NavalOdds::new(40, 0.5))
}

/// `(P(attacker wins), P(both wiped out))` for `a` attacking fleets against `d`.
pub fn fleet_battle(s: &GameState, a: u32, d: u32) -> (f64, f64) {
    let hit = s.rules.naval.fleet_hit.clamp(1, 7);
    let p = (7 - hit) as f64 / 6.0;
    if (p - 0.5).abs() < 1e-12 {
        let o = fleet_odds_half();
        let (a, d) = (a.min(40), d.min(40));
        (o.p_win(a, d), o.p_draw(a, d))
    } else {
        let o = NavalOdds::new(a.max(d) as usize, p);
        (o.p_win(a, d), o.p_draw(a, d))
    }
}

/// Distribution of the defenders left (index = survivors, 0..=d) when ONE attacking fleet
/// fights `d` defenders to the end, each die hitting with probability `p`.
fn one_vs(d: u32, p: f64) -> Vec<f64> {
    // From `j` defenders: P(attacker scores) = p; P(defenders score at least one) = 1 - (1-p)^j.
    // Rounds where nobody scores repeat, so condition on something happening.
    let mut out = vec![0.0; d as usize + 1];
    let mut mass = 1.0; // probability of still fighting with `j` defenders
    let mut j = d;
    while j > 0 && mass > 1e-15 {
        let q = 1.0 - (1.0 - p).powi(j as i32); // defenders hit
        let any = 1.0 - (1.0 - p) * (1.0 - q);
        let hit_only = p * (1.0 - q) / any; // attacker survives, one defender sunk
        let both = p * q / any; // one defender sunk, attacker sunk
        let def_only = (1.0 - p) * q / any; // attacker sunk
        out[j as usize - 1] += mass * both;
        out[j as usize] += mass * def_only;
        mass *= hit_only;
        j -= 1;
    }
    out[0] += mass;
    out
}

/// P(`k` fleets entering a sea one after another sink all `d` defending fleets): the engine
/// fights each entering fleet's battle at once, so a stack can only attack piecemeal.
pub fn chain_clear(s: &GameState, k: u32, d: u32) -> f64 {
    let hit = s.rules.naval.fleet_hit.clamp(1, 7);
    let p = (7 - hit) as f64 / 6.0;
    let (k, d) = (k.min(30) as usize, d.min(30) as usize);
    // f[k][j]: P(clear j defenders with k fleets).
    let mut f = vec![vec![0.0; d + 1]; k + 1];
    for row in f.iter_mut() {
        row[0] = 1.0;
    }
    let dists: Vec<Vec<f64>> = (0..=d as u32).map(|j| one_vs(j, p)).collect();
    for kk in 1..=k {
        for j in 1..=d {
            f[kk][j] = dists[j].iter().enumerate().map(|(left, &pr)| pr * f[kk - 1][left]).sum();
        }
    }
    f[k][d]
}

/// All-pairs sea distances in moves (`FAR` if unreachable), row-major `ns * ns`.
pub fn sea_distances(s: &GameState) -> Vec<u8> {
    let map = &*s.map;
    let ns = map.num_seas();
    let mut dist = vec![FAR; ns * ns];
    let mut queue = Vec::with_capacity(ns);
    for z in 0..ns {
        dist[z * ns + z] = 0;
        queue.clear();
        queue.push(z as SeaId);
        let mut i = 0;
        while i < queue.len() {
            let a = queue[i];
            i += 1;
            let da = dist[z * ns + a as usize];
            for &b in map.sea_neighbours(a) {
                if dist[z * ns + b as usize] == FAR {
                    dist[z * ns + b as usize] = da + 1;
                    queue.push(b);
                }
            }
        }
    }
    dist
}

/// A transport that can carry armies onto a coast: `(owner, sea, armies, ready)`; `ready` means
/// empty but able to load (two turns away rather than one).
#[derive(Clone, Copy, Debug)]
struct Carrier {
    owner: PlayerId,
    zone: SeaId,
    armies: u32,
    ready: bool,
}

/// The sea picture of a position, for every player.
pub struct SeaMap {
    pub ns: usize,
    np: usize,
    pub dist: Vec<u8>,
    pub moves: u8,
    /// Fleets per `[player * ns + sea]`.
    fleets: Vec<u32>,
    carriers: Vec<Carrier>,
}

impl SeaMap {
    /// `None` on maps without seas.
    pub fn new(s: &GameState) -> Option<SeaMap> {
        if !s.map.has_seas() {
            return None;
        }
        let ns = s.map.num_seas();
        let np = s.num_players as usize;
        let mut fleets = vec![0u32; np * ns];
        let cap = s.cargo_cap();
        let mut carriers = Vec::new();
        for sh in &s.ships {
            if sh.kind == ShipKind::Fleet {
                fleets[sh.owner as usize * ns + sh.zone as usize] += 1;
            }
            // Carriers: transports, or fleets under `naval.squadrons`.
            match sh.kind {
                k if !s.carrier(k) => {}
                _ if sh.cargo > 0 => {
                    carriers.push(Carrier { owner: sh.owner, zone: sh.zone, armies: sh.cargo, ready: false })
                }
                _ => {
                    let spare = s
                        .map
                        .sea_coasts(sh.zone)
                        .iter()
                        .filter(|&&t| s.owner[t as usize] == sh.owner)
                        .map(|&t| s.armies[t as usize].saturating_sub(1))
                        .max()
                        .unwrap_or(0);
                    if spare > 0 {
                        carriers.push(Carrier { owner: sh.owner, zone: sh.zone, armies: spare.min(cap), ready: true });
                    }
                }
            }
        }
        Some(SeaMap { ns, np, dist: sea_distances(s), moves: s.rules.naval.ship_moves.max(1), fleets, carriers })
    }

    pub fn d(&self, a: SeaId, b: SeaId) -> u8 {
        self.dist[a as usize * self.ns + b as usize]
    }

    pub fn fleets(&self, p: PlayerId, z: SeaId) -> u32 {
        self.fleets[p as usize * self.ns + z as usize]
    }

    /// Fleets of players other than `p` that can reach `z` within one turn.
    pub fn enemy_fleets_reaching(&self, p: PlayerId, z: SeaId) -> u32 {
        let mut n = 0;
        for q in 0..self.np {
            if q == p as usize {
                continue;
            }
            for y in 0..self.ns {
                if self.dist[y * self.ns + z as usize] <= self.moves {
                    n += self.fleets[q * self.ns + y];
                }
            }
        }
        n
    }

    /// The most fleets any single other player can bring to `z` within one turn (fleets of
    /// different players don't fight together).
    pub fn strongest_enemy_fleets_reaching(&self, p: PlayerId, z: SeaId) -> u32 {
        (0..self.np)
            .filter(|&q| q != p as usize)
            .map(|q| (0..self.ns).filter(|&y| self.dist[y * self.ns + z as usize] <= self.moves).map(|y| self.fleets[q * self.ns + y]).sum())
            .max()
            .unwrap_or(0)
    }

    /// Chance an enemy carrier can get through to `z`, given `p`'s fleets there (plus `extra`,
    /// which may be negative).
    fn passage(&self, s: &GameState, p: PlayerId, q: PlayerId, z: SeaId, extra: i32) -> f64 {
        let guard = (self.fleets(p, z) as i32 + extra).max(0) as u32;
        if guard == 0 {
            return 1.0;
        }
        let escort: u32 = (0..self.ns)
            .filter(|&y| self.dist[y * self.ns + z as usize] <= self.moves)
            .map(|y| self.fleets[q as usize * self.ns + y])
            .sum();
        if escort == 0 {
            0.0
        } else {
            fleet_battle(s, escort, guard).0
        }
    }

    /// Expected enemy armies that could land on `t` (as seen by its owner `p`), with `extra`
    /// more (or fewer) of `p`'s fleets in sea `at`.
    pub fn threat_to_with(&self, s: &GameState, t: TerritoryId, p: PlayerId, at: Option<(SeaId, i32)>) -> f64 {
        let seas = s.map.coast_seas(t);
        if seas.is_empty() {
            return 0.0;
        }
        let mut total = 0.0;
        for c in self.carriers.iter().filter(|c| c.owner != p && s.alive[c.owner as usize]) {
            let reach = if c.ready { 2 * self.moves } else { self.moves };
            let best = seas
                .iter()
                .filter(|&&z| self.d(c.zone, z) <= reach)
                .map(|&z| self.passage(s, p, c.owner, z, at.filter(|a| a.0 == z).map_or(0, |a| a.1)))
                .fold(0.0, f64::max);
            let w = if c.ready { READY_DISCOUNT } else { 1.0 };
            total += w * best * c.armies as f64;
        }
        total
    }

    pub fn threat_to(&self, s: &GameState, t: TerritoryId, p: PlayerId) -> f64 {
        self.threat_to_with(s, t, p, None)
    }

    /// Share of fleets that are `p`'s in each sea next to `p`'s coasts, averaged (0 if none).
    pub fn control(&self, s: &GameState, p: PlayerId) -> f64 {
        let (mut sum, mut n) = (0.0, 0);
        for z in 0..self.ns as SeaId {
            if !s.map.sea_coasts(z).iter().any(|&t| s.owner[t as usize] == p) {
                continue;
            }
            n += 1;
            let all: u32 = (0..self.np as PlayerId).map(|q| self.fleets(q, z)).sum();
            if all > 0 {
                sum += self.fleets(p, z) as f64 / all as f64;
            }
        }
        if n == 0 {
            0.0
        } else {
            sum / n as f64
        }
    }

    /// Enemy coasts a group of `cargo` armies in sea `z` could land on next turn (P(win) at
    /// least `p_min` against the defenders plus `growth`), as `(territory, P(win))`.
    pub fn landable(&self, s: &GameState, p: PlayerId, z: SeaId, cargo: u32, growth: u32, p_min: f64) -> Vec<(TerritoryId, f64)> {
        let mut out = Vec::new();
        if cargo == 0 {
            return out;
        }
        for y in 0..self.ns as SeaId {
            if self.d(z, y) > self.moves {
                continue;
            }
            for &t in s.map.sea_coasts(y) {
                if s.owner[t as usize] == p || out.iter().any(|x: &(TerritoryId, f64)| x.0 == t) {
                    continue;
                }
                let pw = odds().p_win(cargo, s.armies[t as usize] + growth);
                if pw >= p_min {
                    out.push((t, pw));
                }
            }
        }
        out
    }

    /// Number of enemy coasts `p`'s loaded transports could land on next turn (each sea's
    /// transports as one group), counted once each.
    pub fn projection(&self, s: &GameState, p: PlayerId) -> usize {
        let mut groups: Vec<(SeaId, u32)> = Vec::new();
        for c in self.carriers.iter().filter(|c| c.owner == p && !c.ready) {
            match groups.iter_mut().find(|g| g.0 == c.zone) {
                Some(g) => g.1 += c.armies,
                None => groups.push((c.zone, c.armies)),
            }
        }
        let mut seen: Vec<TerritoryId> = Vec::new();
        for (z, cargo) in groups {
            for (t, _) in self.landable(s, p, z, cargo, 1, TAKE_P) {
                if !seen.contains(&t) {
                    seen.push(t);
                }
            }
        }
        seen.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::{Map, RulesConfig};
    use std::sync::Arc;

    fn ship(id: u32, owner: u8, kind: ShipKind, zone: u16, cargo: u32) -> engine::Ship {
        engine::Ship { cargo, units: [cargo, 0, 0], moves_left: 2, ..engine::Ship::new(id, owner, kind, zone) }
    }

    /// An enemy loaded transport next to our coast threatens its cargo; our fleet in that sea
    /// blocks it unless enemy fleets can reach the sea; land maps have no sea threat.
    #[test]
    fn threat_control_and_projection() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas-naval.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        let mut s = GameState::new(map, Arc::new(RulesConfig::default()), 2, 1);
        // Territory 4 coasts sea 0 only; give it to player 0, and an enemy transport (player 1,
        // 3 armies) in sea 1 (one move away).
        let t = 4u16;
        let p = 0u8;
        let prev = s.owner[t as usize];
        s.territory_count[prev as usize] -= 1;
        s.owner[t as usize] = p;
        s.territory_count[p as usize] += 1;
        s.ships = vec![ship(0, 1, ShipKind::Transport, 1, 3)];
        let sm = SeaMap::new(&s).unwrap();
        assert!((sm.threat_to(&s, t, p) - 3.0).abs() < 1e-9);
        assert_eq!(sm.control(&s, p), 0.0);
        // Our fleet in sea 0 with no enemy fleet in reach: blocked.
        s.ships.push(ship(1, p, ShipKind::Fleet, 0, 0));
        let sm = SeaMap::new(&s).unwrap();
        assert_eq!(sm.threat_to(&s, t, p), 0.0);
        assert!(sm.control(&s, p) > 0.0);
        // An enemy fleet that can reach sea 0: partly restored.
        s.ships.push(ship(2, 1, ShipKind::Fleet, 2, 0));
        let sm = SeaMap::new(&s).unwrap();
        let thr = sm.threat_to(&s, t, p);
        assert!(thr > 0.0 && thr < 3.0, "{thr}");
        // The enemy's loaded transport projects onto weakly held coasts of ours.
        assert!(sm.projection(&s, 1) > 0);
        // No seas, no sea map.
        let land = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
        let lm = Arc::new(Map::load(std::path::Path::new(land)).unwrap());
        assert!(SeaMap::new(&GameState::new(lm, Arc::new(RulesConfig::default()), 2, 1)).is_none());
    }

    #[test]
    fn chain_clear_matches_simulation() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas-naval.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        let s = GameState::new(map, Arc::new(RulesConfig::default()), 4, 1);
        // One fleet against one equals the single battle's win + draw.
        let (w, d) = fleet_battle(&s, 1, 1);
        assert!((chain_clear(&s, 1, 1) - (w + d)).abs() < 1e-12);
        assert_eq!(chain_clear(&s, 3, 0), 1.0);
        assert_eq!(chain_clear(&s, 0, 2), 0.0);
        let mut rng = engine::Rng::new(5);
        for &(k, d0) in &[(2u32, 1u32), (3, 2), (4, 3), (2, 3)] {
            let n = 40_000;
            let mut cleared = 0;
            for _ in 0..n {
                let mut d = d0;
                for _ in 0..k {
                    let mut a = 1;
                    while a > 0 && d > 0 {
                        let ha = (rng.die() >= 4) as u32;
                        let hd = (0..d).filter(|_| rng.die() >= 4).count() as u32;
                        a -= hd.min(a);
                        d -= ha.min(d);
                    }
                    if d == 0 {
                        break;
                    }
                }
                cleared += (d == 0) as u32;
            }
            let sim = cleared as f64 / n as f64;
            assert!((sim - chain_clear(&s, k, d0)).abs() < 0.012, "{k}v{d0}: sim {sim} vs {}", chain_clear(&s, k, d0));
        }
    }
}
