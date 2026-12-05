//! Rebuild positions from game logs and dump per-player position features (`arena features`).
//!
//! The board is rebuilt from events alone (docs/log-format.md), and checked against every
//! `turn_end` line, so a log that doesn't replay is reported rather than silently mislabelled.
//! At each sampled `turn_end` (the next player is about to start a turn) one row per living
//! player is written: `ai::features` plus the player's final placement.

use ai::features::{self, NAMES, NUM};
use engine::cards::Card;
use engine::{Event, GameState, Map, RulesConfig, Ship};
use engine::politics::ReformKind;
use serde::Deserialize;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

#[derive(Deserialize)]
struct PlayerHdr {
    name: String,
}

/// Union of the log line types; only the fields used here.
#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    map_file: Option<String>,
    map_id: Option<String>,
    seed: Option<u64>,
    rules: Option<RulesConfig>,
    players: Option<Vec<PlayerHdr>>,
    owner: Option<Vec<u8>>,
    armies: Option<Vec<u32>>,
    current: Option<u8>,
    events: Option<Vec<Event>>,
    turn: Option<u32>,
    round: Option<u32>,
    territories: Option<Vec<u32>>,
    cards: Option<Vec<u32>>,
    income: Option<Vec<u32>>,
    /// Scaled province income: points carried per seat (turn_end).
    income_carry: Option<Vec<u32>>,
    placements: Option<Vec<u8>>,
    reason: Option<String>,
    turns: Option<u32>,
    /// Marshal ruleset snapshot (setup and turn_end lines).
    marshals: Option<Vec<engine::Marshal>>,
    /// Unit types: per-territory cavalry and artillery (setup), each player's units by type
    /// (turn_end).
    cavalry: Option<Vec<u32>>,
    artillery: Option<Vec<u32>>,
    units: Option<Vec<engine::Kinds>>,
    /// Ships at the start (scenario setups).
    ships: Option<Vec<SetupShip>>,
}

#[derive(Deserialize)]
struct SetupShip {
    id: engine::ShipId,
    owner: u8,
    kind: engine::ShipKind,
    zone: engine::SeaId,
}

pub struct GameRows {
    /// One `games.csv` line (without the game index).
    pub meta: String,
    /// `rows.csv` lines, each starting with a `{game}` placeholder.
    pub rows: Vec<String>,
}

pub fn games_header(max_players: usize) -> String {
    let mut h = "game,file,map,card_bonus,players,reason,turns".to_string();
    for i in 0..max_players {
        let _ = write!(h, ",agent{i}");
    }
    h
}

pub fn rows_header() -> String {
    let mut h = "game,turn,round,alive,seat".to_string();
    for n in NAMES {
        let _ = write!(h, ",{n}");
    }
    h.push_str(",placement,won,target");
    h
}

fn ship_mut(s: &mut GameState, id: engine::ShipId) -> Result<&mut Ship, String> {
    s.ships.iter_mut().find(|sh| sh.id == id).ok_or_else(|| format!("unknown ship {id}"))
}

fn take_card(hand: &mut Vec<Card>, c: &Card) -> Result<(), String> {
    let i = hand.iter().position(|h| h == c).ok_or("traded card not in hand")?;
    hand.remove(i);
    Ok(())
}

/// Unit types: the typed part of an event (cavalry and artillery per territory; infantry is
/// the rest of the totals). Old logs have no typed fields and no unit types.
fn apply_typed(s: &mut GameState, e: &Event) {
    if s.cavalry.is_empty() {
        return;
    }
    let mut change = |t: u16, k: &engine::Kinds, sign: i64| {
        let t = t as usize;
        s.cavalry[t] = (s.cavalry[t] as i64 + sign * k[1] as i64) as u32;
        s.artillery[t] = (s.artillery[t] as i64 + sign * k[2] as i64) as u32;
    };
    match e {
        Event::Placed { territory, count, unit: Some(u), .. } => {
            let mut k = [0; 3];
            k[u.index()] = *count;
            change(*territory, &k, 1);
        }
        Event::Battle { from, to, by_unit: Some(u), landing, .. } => {
            if !landing {
                change(*from, &u.attacker, -1);
            }
            change(*to, &u.defender, -1);
        }
        Event::Loaded { from, units: Some(k), .. } => change(*from, k, -1),
        Event::Unloaded { to, units: Some(k), .. } => change(*to, k, 1),
        Event::LandingEnded { to, conquered: true, units: Some(k), .. } => {
            s.cavalry[*to as usize] = k[1];
            s.artillery[*to as usize] = k[2];
        }
        Event::Moved { from, to, units: Some(k), .. } | Event::ArmyMoved { from, to, units: Some(k), .. } => {
            change(*from, k, -1);
            change(*to, k, 1);
        }
        Event::ArmyExpelled { from, to, units: Some(k), .. } => {
            change(*from, k, -1);
            if let Some(t) = to {
                change(*t, k, 1);
            }
        }
        Event::ArmyLosses { territory, by_unit: Some(k), .. }
        | Event::Pursuit { territory, by_unit: Some(k), .. }
        | Event::Attrition { territory, by_unit: Some(k), .. }
        | Event::Uprising { territory, by_unit: Some(k), .. } => change(*territory, k, -1),
        Event::StayedRegardless { territory, attacker_losses, defender_losses, .. } => {
            change(*territory, attacker_losses, -1);
            change(*territory, defender_losses, -1);
        }
        _ => {}
    }
}

fn apply_event(s: &mut GameState, e: &Event) -> Result<(), String> {
    apply_typed(s, e);
    match e {
        Event::Placed { territory, count, .. } => s.armies[*territory as usize] += count,
        Event::Battle { from, to, attacker_losses, defender_losses, landing, .. } => {
            if !landing {
                s.armies[*from as usize] -= attacker_losses;
            }
            s.armies[*to as usize] -= defender_losses;
        }
        Event::Conquered { player, to, previous_owner, .. } => {
            s.owner[*to as usize] = *player;
            s.territory_count[*player as usize] += 1;
            s.territory_count[*previous_owner as usize] -= 1;
        }
        Event::Attrition { territory, count, .. } => s.armies[*territory as usize] -= count,
        // Marshal ruleset: armies are an overlay on the totals; only their moves change totals.
        Event::ArmyMoved { from, to, count, .. } => {
            s.armies[*from as usize] -= count;
            s.armies[*to as usize] += count;
        }
        // Battle ruleset: losses away from the battle's two territories.
        Event::ArmyLosses { territory, count, .. } | Event::Pursuit { territory, count, .. } => {
            s.armies[*territory as usize] -= count;
        }
        Event::Retreat { .. } | Event::ArmyJoined { .. } | Event::ArmyBattle { .. }
        | Event::MarshalVictory { .. }
        | Event::MarshalLevel { .. }
        | Event::MarshalLost { .. }
        | Event::MarshalPlaced { .. }
        | Event::ArmySize { .. }
        | Event::ReinforcementsLost { .. } => {}
        Event::Moved { from, to, count, .. } => {
            s.armies[*from as usize] -= count;
            s.armies[*to as usize] += count;
        }
        Event::CardsTraded { player, cards, .. } => {
            for c in cards {
                take_card(&mut s.hands[*player as usize], c)?;
            }
            s.trades += 1;
        }
        Event::CardDrawn { player, card } => s.hands[*player as usize].push(*card),
        Event::Eliminated { player, by, .. } => {
            s.alive[*player as usize] = false;
            let taken = std::mem::take(&mut s.hands[*player as usize]);
            if !s.is_minor(*by) {
                s.hands[*by as usize].extend(taken);
            }
        }
        Event::TurnStarted { player, turn, round, .. } => {
            s.current = *player;
            s.turn = *turn;
            s.round = *round;
        }
        Event::GameOver { .. } | Event::NavalBattle { .. } | Event::TradeIncome { .. } => {}
        Event::Reformed { player, failed: false, reform, .. } => {
            let i = *player as usize;
            match reform {
                None | Some(ReformKind::Standard) => s.reformed[i] = true,
                Some(ReformKind::Decay) => s.nations.decay_reformed[i] = true,
                Some(ReformKind::Defeat) => s.nations.defeat_reformed[i] = true,
            }
        }
        Event::Reformed { .. } | Event::Subsidy { .. } | Event::SubsidyReceived { .. } => {}
        Event::ReformUnlocked { player, .. } => s.nations.defeat_unlocked[*player as usize] = true,
        // Uprisings (phase 5b).
        Event::Uprising { player, rebels, territory, armies, losses, taken, .. } => {
            let t = *territory as usize;
            if *taken {
                s.owner[t] = *rebels;
                s.territory_count[*player as usize] -= 1;
                s.territory_count[*rebels as usize] += 1;
                s.armies[t] = *armies;
                s.alive[*rebels as usize] = true;
                if !s.cavalry.is_empty() {
                    s.cavalry[t] = 0;
                    s.artillery[t] = 0;
                }
            } else {
                s.armies[t] -= losses;
            }
        }
        Event::Liberated { player, territory, rebels, joined, .. } => {
            let t = *territory as usize;
            s.owner[t] = *player;
            s.territory_count[*player as usize] += 1;
            s.territory_count[*rebels as usize] -= 1;
            s.armies[t] = *joined;
            if !s.cavalry.is_empty() {
                s.cavalry[t] = 0;
                s.artillery[t] = 0;
            }
        }
        Event::Unrest { player, level, .. } | Event::Appeased { player, level, .. } | Event::TreatyBroken { player, level, .. } => {
            s.unrest[*player as usize] = *level
        }
        // Offers change no board state (payments arrive as `subsidy_received`).
        Event::OfferMade { .. } | Event::OfferAnswered { .. } | Event::OfferCountered { .. } => {}
        // Access ends with a choice: the decision itself changes nothing; staying regardless
        // fights for the territory (the guest's units were part of its total).
        Event::AccessLost { .. } | Event::MarshalRookie { .. } => {}
        Event::StayedRegardless { player, host, territory, attacker_losses, defender_losses, won, .. } => {
            let t = *territory as usize;
            s.armies[t] -= engine::units::total(attacker_losses) + engine::units::total(defender_losses);
            if *won {
                s.owner[t] = *player;
                s.territory_count[*player as usize] += 1;
                s.territory_count[*host as usize] -= 1;
            }
        }
        // Standing access: an expelled guest goes home (or disbands); overstaying raises unrest.
        Event::ArmyExpelled { from, to, count, .. } => {
            s.armies[*from as usize] -= count;
            if let Some(t) = to {
                s.armies[*t as usize] += count;
            }
        }
        Event::Overstay { player, host, level, host_unrest, .. } => s.unrest[if *host_unrest { *host } else { *player } as usize] = *level,
        Event::Revolt { player, rebels, territory, armies, .. } => {
            let t = *territory as usize;
            s.owner[t] = *rebels;
            s.territory_count[*player as usize] -= 1;
            s.territory_count[*rebels as usize] += 1;
            s.armies[t] = *armies;
            s.alive[*rebels as usize] = true;
            s.unrest[*player as usize] = 0;
            if !s.cavalry.is_empty() {
                s.cavalry[t] = 0;
                s.artillery[t] = 0;
            }
        }
        // Naval ruleset: ships are rebuilt too, since cargo counts as armies in turn_end.
        Event::ShipBuilt { player, ship, ship_kind, zone } => s.ships.push(Ship::new(*ship, *player, *ship_kind, *zone)),
        Event::Loaded { ship, from, count, units, .. } => {
            s.armies[*from as usize] -= count;
            let sh = ship_mut(s, *ship)?;
            let mut k = sh.units;
            engine::units::add(&mut k, &units.unwrap_or([*count, 0, 0]));
            sh.set_units(k);
        }
        Event::ShipMoved { ship, to, .. } => ship_mut(s, *ship)?.zone = *to,
        Event::ShipSunk { ship, .. } => s.ships.retain(|sh| sh.id != *ship),
        Event::Unloaded { ship, to, count, units, .. } => {
            let sh = ship_mut(s, *ship)?;
            let mut k = sh.units;
            let u = units.unwrap_or_else(|| engine::units::take_in_order(&k, *count, &engine::units::MOVE_ORDER));
            engine::units::sub(&mut k, &u);
            sh.set_units(k);
            s.armies[*to as usize] += count;
        }
        // Phase 4: cargo changes, landings fought as battles (the party is at sea until it
        // ends), and marshal and group events (marshals aren't replayed here).
        Event::CargoChanged { ship, count, units } => ship_mut(s, *ship)?.set_units(units.unwrap_or([*count, 0, 0])),
        Event::LandingStarted { ships, .. } => {
            for i in ships {
                ship_mut(s, *i)?.set_units([0; 3]);
            }
        }
        Event::LandingEnded { to, conquered: true, landed, .. } => s.armies[*to as usize] = *landed,
        Event::LandingEnded { .. }
        | Event::Embarked { .. }
        | Event::ArmyLanded { .. }
        | Event::ShipGrouped { .. }
        | Event::MarshalLostAtSea { .. }
        | Event::Banked { .. } => {}
        Event::Landed { player, ship, to, count, attacker_losses, defender_losses, conquered, previous_owner, .. } => {
            ship_mut(s, *ship)?.cargo = 0;
            s.armies[*to as usize] -= defender_losses;
            if *conquered {
                s.owner[*to as usize] = *player;
                s.armies[*to as usize] = count - attacker_losses;
                s.territory_count[*player as usize] += 1;
                s.territory_count[*previous_owner as usize] -= 1;
            }
        }
    }
    Ok(())
}

/// Replay one log file. `every`: snapshot at turn_end lines whose turn is a multiple of it.
pub fn game_rows(path: &Path, every: u32) -> Result<GameRows, String> {
    let text = crate::read_log(path).map_err(|e| e.to_string())?;
    rows_from_log(&text, &path.to_string_lossy(), every)
}

/// Replay a log's text. `label` goes in the `file` column; the map is loaded from the header's
/// `map_file` (relative to the current directory).
pub fn rows_from_log(text: &str, label: &str, every: u32) -> Result<GameRows, String> {
    let mut lines = text.lines();
    let parse = |l: &str| serde_json::from_str::<Line>(l).map_err(|e| e.to_string());
    let h = parse(lines.next().ok_or("empty log")?)?;
    if h.kind != "header" {
        return Err("first line is not a header".into());
    }
    let map_file = h.map_file.ok_or("no map_file")?;
    let map = Arc::new(Map::load(Path::new(&map_file)).map_err(|e| format!("{map_file}: {e}"))?);
    let rules = Arc::new(h.rules.ok_or("no rules")?);
    let players = h.players.ok_or("no players")?;
    let np = players.len();
    let mut s = GameState::new(map, rules.clone(), np as u8, h.seed.unwrap_or(0));
    let setup = parse(lines.next().ok_or("no setup")?)?;
    s.owner = setup.owner.ok_or("setup without owner")?;
    s.armies = setup.armies.ok_or("setup without armies")?;
    s.current = setup.current.unwrap_or(0);
    if !s.cavalry.is_empty() {
        let n = s.armies.len();
        s.cavalry = setup.cavalry.unwrap_or_else(|| vec![0; n]);
        s.artillery = setup.artillery.unwrap_or_else(|| vec![0; n]);
    }
    s.territory_count = vec![0; np];
    for &o in &s.owner {
        s.territory_count[o as usize] += 1;
    }
    s.hands = vec![Vec::new(); np];
    s.trades = 0;
    s.ships.clear();
    for sh in setup.ships.iter().flatten() {
        s.ships.push(Ship::new(sh.id, sh.owner, sh.kind, sh.zone));
    }
    // Marshals come from the turn_end snapshots (the features are taken there).
    s.marshals.clear();

    // (turn, round, alive count, per-player features) awaiting the result.
    let mut snaps: Vec<(u32, u32, usize, Vec<[f64; NUM]>)> = Vec::new();
    let mut feats = Vec::new();
    let mut result: Option<(Vec<u8>, String, u32)> = None;
    for l in lines {
        let l = parse(l)?;
        match l.kind.as_str() {
            "action" => {
                for e in l.events.iter().flatten() {
                    apply_event(&mut s, e)?;
                }
            }
            "turn_end" => {
                // Marshal ruleset: armies come from the turn_end snapshot (exact).
                if let Some(m) = l.marshals {
                    s.marshals = m;
                }
                // Scaled income: the carried points come from the snapshot too.
                if let Some(c) = l.income_carry {
                    s.income_carry = c;
                }
                let st = s.stats();
                let turn = l.turn.unwrap_or(0);
                if Some(&st.territories) != l.territories.as_ref()
                    || Some(&st.armies) != l.armies.as_ref()
                    || Some(&st.cards) != l.cards.as_ref()
                    || Some(&st.income) != l.income.as_ref()
                {
                    return Err(format!("replay diverges from the log at turn {turn}"));
                }
                if let Some(u) = &l.units {
                    let mut mine = vec![[0u32; 3]; np];
                    for t in 0..s.map.num_territories() as u16 {
                        engine::units::add(&mut mine[s.owner[t as usize] as usize], &s.kinds_at(t));
                    }
                    if &mine != u {
                        return Err(format!("unit types diverge from the log at turn {turn}"));
                    }
                }
                let alive = s.alive.iter().filter(|&&a| a).count();
                if alive > 1 && every > 0 && turn % every == 0 {
                    features::features(&s, &mut feats);
                    snaps.push((turn, l.round.unwrap_or(0), alive, feats.clone()));
                }
            }
            "result" => {
                result = Some((l.placements.ok_or("result without placements")?, l.reason.unwrap_or_default(), l.turns.unwrap_or(0)));
            }
            _ => {}
        }
    }
    let (placements, reason, turns) = result.ok_or("log has no result (unfinished game?)")?;
    let place_of = |p: usize| placements.iter().position(|&q| q as usize == p).unwrap_or(np);
    // Training target: 1 for the winner of a conquest; a turn-limit game is a draw shared by
    // the players still alive at the end (adjudication by territory count is not a win).
    // Minor powers (scenarios) are not a side that can win: no rows, not survivors.
    let survivors = (0..np).filter(|&p| s.alive[p] && !s.is_minor(p as u8)).count().max(1);
    let target = |p: usize| -> f64 {
        if reason == "turn_limit" {
            if s.alive[p] {
                1.0 / survivors as f64
            } else {
                0.0
            }
        } else {
            (place_of(p) == 0) as u8 as f64
        }
    };
    let mut rows = Vec::with_capacity(snaps.len() * np);
    for (turn, round, alive, f) in &snaps {
        for (p, fp) in f.iter().enumerate() {
            // Eliminated players have all-zero features and are skipped (they can't win).
            if fp.iter().all(|&x| x == 0.0) || s.is_minor(p as u8) {
                continue;
            }
            let mut r = format!("{{game}},{turn},{round},{alive},{p}");
            for x in fp {
                let _ = write!(r, ",{x:.5}");
            }
            let pl = place_of(p);
            let _ = write!(r, ",{pl},{},{:.5}", (pl == 0) as u8, target(p));
            rows.push(r);
        }
    }
    let card_bonus = serde_json::to_value(rules.card_bonus).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let mut meta = format!(
        "{},{},{card_bonus},{np},{reason},{turns}",
        csv_quote(label),
        h.map_id.unwrap_or_default()
    );
    for p in &players {
        let _ = write!(meta, ",{}", csv_quote(&p.name));
    }
    Ok(GameRows { meta, rows })
}

fn csv_quote(s: &str) -> String {
    if s.contains([',', '"']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
