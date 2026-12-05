//! One-line text for an action line, as the web viewer's `describeAction` (viewer/js/log.js and
//! naval.js) writes it: "Turn 12 · greedy#0 blitzes Redbank from Greyford — lost 2, killed 3,
//! conquered". Works on the raw JSON so unknown kinds still read sensibly.

use crate::replay::{Replay, Step};
use serde_json::Value;

fn num(v: &Value, k: &str) -> Option<u64> {
    v.get(k).and_then(Value::as_u64)
}

fn n_or_q(v: &Value, k: &str) -> String {
    num(v, k).map(|n| n.to_string()).unwrap_or_else(|| "?".into())
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Units by type in words (playtest 3): "2 infantry, 1 cavalry"; "0" when empty.
fn kinds_text(k: Option<&Value>) -> String {
    let Some(a) = k.and_then(Value::as_array) else { return "?".into() };
    let n: Vec<u64> = (0..3).map(|i| a.get(i).and_then(Value::as_u64).unwrap_or(0)).collect();
    kinds_words(&[n[0], n[1], n[2]])
}

fn kinds_words(k: &[u64; 3]) -> String {
    let parts: Vec<String> = k.iter().zip(["infantry", "cavalry", "artillery"]).filter(|(n, _)| **n > 0).map(|(n, l)| format!("{n} {l}")).collect();
    if parts.is_empty() {
        "0".into()
    } else {
        parts.join(", ")
    }
}

/// The summed `by_unit` of a line's battle events, if they carry one: (attacker, defender).
fn battle_kinds(evs: &[Value]) -> Option<([u64; 3], [u64; 3])> {
    let (mut a, mut d) = ([0u64; 3], [0u64; 3]);
    let mut any = false;
    for b in evs.iter().filter(|b| b.get("kind").and_then(Value::as_str) == Some("battle")) {
        let Some(u) = b.get("by_unit") else { continue };
        any = true;
        for (side, out) in [("attacker", &mut a), ("defender", &mut d)] {
            if let Some(x) = u.get(side).and_then(Value::as_array) {
                for i in 0..3 {
                    out[i] += x.get(i).and_then(Value::as_u64).unwrap_or(0);
                }
            }
        }
    }
    any.then_some((a, d))
}

/// Diplomacy round: "trade treaty for 5 rounds (+3 points)".
fn deal_text(a: &Value) -> String {
    let deal = match a.get("deal").and_then(Value::as_str) {
        Some("peace") => "non-aggression",
        Some("access") => "military access",
        Some(d) => d,
        None => "?",
    };
    let pay = num(a, "payment").filter(|&p| p > 0).map(|p| format!(" (+{p} points)")).unwrap_or_default();
    format!("{deal} treaty for {} rounds{pay}", n_or_q(a, "rounds"))
}

struct Namer<'a>(&'a Replay);

impl Namer<'_> {
    fn terr(&self, v: &Value, k: &str) -> String {
        match num(v, k) {
            Some(t) if (t as usize) < self.0.map.num_territories() => self.0.map.def.territories[t as usize].name.clone(),
            Some(t) => format!("#{t}"),
            None => "?".into(),
        }
    }
    fn sea(&self, v: &Value, k: &str) -> String {
        match num(v, k) {
            Some(z) if (z as usize) < self.0.map.num_seas() => self.0.map.sea_name(z as u16).to_string(),
            Some(z) => format!("Sea {z}"),
            None => "?".into(),
        }
    }
    fn player(&self, v: &Value, k: &str) -> String {
        num(v, k).map(|p| self.0.player_name(p)).unwrap_or_else(|| "?".into())
    }
    /// The victory city on territory `v[k]`, if it is one.
    fn city(&self, v: &Value, k: &str) -> Option<String> {
        let t = num(v, k)?;
        self.0.victory_cities.iter().find(|(c, _)| *c as u64 == t).map(|(_, name)| name.clone())
    }
    fn marshal(&self, v: &Value, k: &str) -> String {
        match num(v, k) {
            Some(m) => match self.0.marshal_names.get(m as usize) {
                Some(name) if !name.is_empty() => name.clone(),
                _ => format!("army {m}"),
            },
            None => "an army".into(),
        }
    }
}

/// An action object alone (a decision candidate), as the action text without its events:
/// "Player 2 (greedy) attacks Redbank from Greyford with 3 dice".
pub fn action_text(a: &Value, player: u8, r: &Replay) -> String {
    body(a, &[], player, r)
}

/// One event as a short line for the decision panel: its kind and fields, with territory,
/// sea and player names filled in ("battle: from Greyford, to Redbank, attacker_losses 1, ...").
pub fn event_text(e: &Value, r: &Replay) -> String {
    let nm = Namer(r);
    let kind = e.get("kind").and_then(Value::as_str).unwrap_or("?");
    let naval_zone = matches!(kind, "ship_moved");
    let mut parts = Vec::new();
    if let Some(o) = e.as_object() {
        for (k, v) in o {
            if k == "kind" {
                continue;
            }
            let text = match k.as_str() {
                "to" if kind == "subsidy" => nm.player(e, k),
                "player" | "by" | "attacker" | "defender" | "previous_owner" | "owner" | "rebels" => nm.player(e, k),
                "territory" => nm.terr(e, k),
                "from" | "to" if naval_zone => nm.sea(e, k),
                "from" | "to" if v.is_u64() => nm.terr(e, k),
                "zone" => nm.sea(e, k),
                "marshal" => nm.marshal(e, k),
                _ => match v {
                    Value::String(x) => x.clone(),
                    other => other.to_string(),
                },
            };
            parts.push(format!("{} {text}", k.replace('_', " ")));
        }
    }
    format!("{}: {}", kind.replace('_', " "), parts.join(", "))
}

/// "the Peace of Basel (France–Prussia)", or "the treaty France–Prussia" without a name.
pub fn treaty_text(t: &crate::replay::Treaty, r: &Replay) -> String {
    let pair = format!("{}–{}", r.player_name(t.players[0] as u64), r.player_name(t.players[1] as u64));
    if t.name.is_empty() {
        format!("the treaty {pair}")
    } else {
        format!("{} ({pair})", t.name)
    }
}

pub fn describe(st: &Step, r: &Replay) -> String {
    let nm = Namer(r);
    // The game round (a full rotation of the seats), not the per-seat turn counter: with 15
    // seats France's second turn is turn 16 but round 2. Old logs without rounds keep turns.
    let prefix = if st.turn == 0 {
        "Setup".to_string()
    } else if st.round > 0 {
        format!("Round {}", st.round)
    } else {
        format!("Turn {}", st.turn)
    };
    let evs = &st.events;
    let kind = st.action.get("kind").and_then(Value::as_str).unwrap_or("?");
    let body = body(&st.action, evs, st.player, r);
    let mut extras: Vec<String> = Vec::new();
    let mut sunk = 0u64;
    let mut battle_done = false;
    for e in evs {
        match e.get("kind").and_then(Value::as_str).unwrap_or("") {
            // Several rounds in one line (a landing): one total.
            "battle" if !battle_done => {
                battle_done = true;
                let (mut al, mut dl) = (0, 0);
                for b in evs.iter().filter(|b| b.get("kind").and_then(Value::as_str) == Some("battle")) {
                    al += num(b, "attacker_losses").unwrap_or(0);
                    dl += num(b, "defender_losses").unwrap_or(0);
                }
                extras.push(match battle_kinds(evs) {
                    // Unit types (playtest 3): "lost 2 infantry, 1 cavalry; killed 3 infantry".
                    Some((a, d)) => format!(
                        "lost {}; killed {}",
                        if al == 0 { "none".into() } else { kinds_words(&a) },
                        if dl == 0 { "none".into() } else { kinds_words(&d) }
                    ),
                    None => format!("lost {al}, killed {dl}"),
                })
            }
            "conquered" => {
                if !matches!(kind, "occupy" | "occupy_units") {
                    extras.push("conquered".into());
                }
                if let Some(city) = nm.city(e, "to") {
                    extras.push(format!("took {city} (VP)"));
                }
            }
            "reformed" if e.get("failed").and_then(Value::as_bool) == Some(true) => extras.push("the reform failed".into()),
            "reformed" if kind != "reform" => extras.push(format!("{} reforms", nm.player(e, "player"))),
            "uprising" => {
                let (who, at) = (nm.player(e, "rebels"), nm.terr(e, "territory"));
                if e.get("taken").and_then(Value::as_bool) == Some(true) {
                    extras.push(format!("uprising: {who} take {at} from {} ({} partisans)", nm.player(e, "player"), n_or_q(e, "armies")))
                } else {
                    extras.push(format!("uprising in {at} put down ({} lost)", n_or_q(e, "losses")))
                }
            }
            "liberated" => extras.push(format!(
                "{} liberated by {} ({} join)",
                nm.terr(e, "territory"),
                nm.player(e, "player"),
                n_or_q(e, "joined")
            )),
            "subsidy_received" => extras.push(format!("{} receives a subsidy of {}", nm.player(e, "player"), n_or_q(e, "amount"))),
            "reform_unlocked" => extras.push(format!(
                "{} may reform after defeat ({})",
                nm.player(e, "player"),
                if e.get("reason").and_then(Value::as_str) == Some("capital") { "capital lost" } else { "army broken" }
            )),
            "unrest" if e.get("passive").and_then(Value::as_bool) == Some(true) => {
                extras.push(format!("{} restless: idle against its rival (unrest {})", nm.player(e, "player"), n_or_q(e, "level")))
            }
            "unrest" if num(e, "level").unwrap_or(0) >= 3 => {
                extras.push(format!("unrest in {} at {}", nm.player(e, "player"), n_or_q(e, "level")))
            }
            "trade_income" => extras.push(format!(
                "{} +{} trade from {}",
                nm.player(e, "player"),
                n_or_q(e, "amount"),
                nm.sea(e, "zone")
            )),
            "reinforcements_lost" => extras.push(format!("{} reinforcements lost", n_or_q(e, "count"))),
            "eliminated" => extras.push(format!("eliminated {}", nm.player(e, "player"))),
            "placed" if e.get("source").and_then(Value::as_str) == Some("card_bonus") => {
                extras.push(format!("+{} card bonus on {}", num(e, "count").unwrap_or(0), nm.terr(e, "territory")))
            }
            "moved" if matches!(kind, "attack" | "blitz") => extras.push(format!("moved {} in", n_or_q(e, "count"))),
            "card_drawn" => extras.push("drew a card".into()),
            "game_over" => extras.push(format!("game over ({})", e.get("reason").and_then(Value::as_str).unwrap_or("?"))),
            "naval_battle" => extras.push(format!(
                "sea battle in {} vs {}: lost {}, sank {}",
                nm.sea(e, "zone"),
                nm.player(e, "defender"),
                plural(num(e, "attacker_losses").unwrap_or(0), "fleet", "fleets"),
                plural(num(e, "defender_losses").unwrap_or(0), "fleet", "fleets")
            )),
            "ship_sunk" => sunk += 1,
            "landed" => {
                let (al, dl) = (num(e, "attacker_losses").unwrap_or(0), num(e, "defender_losses").unwrap_or(0));
                if e.get("conquered").and_then(Value::as_bool) == Some(true) {
                    extras.push(format!("lost {al}, killed {dl}, conquered ({} move in)", num(e, "count").unwrap_or(0).saturating_sub(al)));
                    if let Some(city) = nm.city(e, "to") {
                        extras.push(format!("took {city} (VP)"));
                    }
                } else {
                    extras.push(format!("repelled: lost {al}, killed {dl}"))
                }
            }
            // A landing that wins also logs `conquered` (above).
            "landing_ended" if e.get("conquered").and_then(Value::as_bool) != Some(true) => {
                extras.push("the landing is thrown back".into())
            }
            "attrition" => extras.push(format!(
                "{} lost {} to attrition on {}",
                nm.player(e, "player"),
                if e.get("by_unit").is_some() { kinds_text(e.get("by_unit")) } else { n_or_q(e, "count") },
                nm.terr(e, "territory")
            )),
            "retreat" => extras.push(format!("{} retreated", nm.player(e, "player"))),
            "revolt" => extras.push(format!("revolt in {}", nm.terr(e, "territory"))),
            // Standing access (second diplomacy round).
            "army_expelled" => extras.push(match num(e, "to") {
                Some(_) => format!("{} leaves {} for {} (access over)", nm.marshal(e, "marshal"), nm.terr(e, "from"), nm.terr(e, "to")),
                None => format!("{} disbands in {} (access over)", nm.marshal(e, "marshal"), nm.terr(e, "from")),
            }),
            "overstay" => extras.push(format!(
                "{} overstays in {} ({}unrest {}{})",
                nm.player(e, "player"),
                nm.terr(e, "territory"),
                if e.get("host_unrest").and_then(Value::as_bool) == Some(true) { format!("{}'s ", nm.player(e, "host")) } else { String::new() },
                n_or_q(e, "level"),
                if e.get("beta").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 { format!(", {} less friendly", nm.player(e, "host")) } else { String::new() }
            )),
            // Rules round 3.
            "offer_countered" => extras.push(format!(
                "{} counters: a {}",
                nm.player(e, "player"),
                deal_text(e)
            )),
            "access_lost" => extras.push(format!(
                "{}'s access to {} has ended: {} must leave or stay",
                nm.player(e, "player"),
                nm.player(e, "host"),
                nm.marshal(e, "marshal")
            )),
            // The slot's old name (the killed marshal): names update after this step.
            "marshal_rookie" => extras.push(format!(
                "{} returns as a rookie, in {}'s place ({})",
                e.get("name").and_then(Value::as_str).unwrap_or("a new marshal"),
                nm.marshal(e, "marshal"),
                nm.player(e, "player")
            )),
            "marshal_lost" => extras.push(format!(
                "{} {}",
                nm.marshal(e, "marshal"),
                e.get("fate").and_then(Value::as_str).map(|f| format!("was {f}")).unwrap_or_else(|| "was lost".into())
            )),
            _ => {}
        }
    }
    if sunk > 0 && !evs.iter().any(|e| e.get("kind").and_then(Value::as_str) == Some("naval_battle")) {
        extras.push(format!("{} sunk", plural(sunk, "ship", "ships")));
    }
    if extras.is_empty() {
        format!("{prefix} · {body}")
    } else {
        format!("{prefix} · {body} — {}", extras.join(", "))
    }
}

fn body(a: &Value, evs: &[Value], player: u8, r: &Replay) -> String {
    let nm = Namer(r);
    let who = r.player_name(player as u64);
    let find = |k: &str| evs.iter().find(|e| e.get("kind").and_then(Value::as_str) == Some(k));
    let kind = a.get("kind").and_then(Value::as_str).unwrap_or("?");
    match kind {
        // With unit types the `placed` event names the type (absent: infantry); playtest 3:
        // "France places 1 infantry in Lombardy".
        "place" => {
            let placed = find("placed");
            let unit = placed.and_then(|e| e.get("unit")).and_then(Value::as_str);
            if unit.is_some() || r.rules.pointer("/units/enabled").and_then(Value::as_bool) == Some(true) {
                format!("{who} places {} {} in {}", n_or_q(a, "count"), unit.unwrap_or("infantry"), nm.terr(a, "territory"))
            } else {
                format!("{who} places {} on {}", n_or_q(a, "count"), nm.terr(a, "territory"))
            }
        }
        "trade_cards" => match find("cards_traded").and_then(|e| num(e, "armies")) {
            Some(n) => format!("{who} trades cards for {n} armies"),
            None => format!("{who} trades cards"),
        },
        // Garrison battles (`battles.garrison`): the garrison opens a battle in rounds.
        "blitz" | "attack" if r.rules.pointer("/battles/garrison").and_then(Value::as_bool) == Some(true) => {
            format!("{who} attacks {} from {} with the garrison", nm.terr(a, "to"), nm.terr(a, "from"))
        }
        "attack" => format!(
            "{who} attacks {} from {}{}",
            nm.terr(a, "to"),
            nm.terr(a, "from"),
            num(a, "dice").map(|d| format!(" with {d} dice")).unwrap_or_default()
        ),
        "blitz" => format!("{who} blitzes {} from {}", nm.terr(a, "to"), nm.terr(a, "from")),
        "occupy" | "occupy_units" => {
            let what = if kind == "occupy" { n_or_q(a, "count") } else { kinds_text(a.get("units")) };
            let into = find("moved").map(|m| nm.terr(m, "to")).unwrap_or_else(|| "conquered territory".into());
            format!("{who} moves {what} into {into}")
        }
        "fortify" => format!("{who} fortifies {} with {} from {}", nm.terr(a, "to"), n_or_q(a, "count"), nm.terr(a, "from")),
        "fortify_units" => {
            format!("{who} fortifies {} with {} from {}", nm.terr(a, "to"), kinds_text(a.get("units")), nm.terr(a, "from"))
        }
        "raise" => format!(
            "{who} raises {} {} on {}",
            n_or_q(a, "count"),
            a.get("unit").and_then(Value::as_str).unwrap_or("?"),
            nm.terr(a, "territory")
        ),
        "end_attack" => format!("{who} ends attacks"),
        "reform" => match find("reformed") {
            Some(e) if e.get("failed").and_then(Value::as_bool) == Some(true) => {
                format!("{who} attempts a reform ({} points)", n_or_q(e, "cost"))
            }
            Some(e) => match e.get("reform").and_then(Value::as_str) {
                Some("decay") => format!("{who} reforms and ends its decay ({} points)", n_or_q(e, "cost")),
                Some("defeat") => format!(
                    "{who} reforms after defeat ({} points{})",
                    n_or_q(e, "cost"),
                    num(e, "militia").filter(|&m| m > 0).map(|m| format!(", +{m} militia")).unwrap_or_default()
                ),
                _ => format!("{who} reforms ({} points)", n_or_q(e, "cost")),
            },
            None => format!("{who} reforms"),
        },
        "subsidy" => format!("{who} subsidises {} with {}", nm.player(a, "to"), plural(num(a, "amount").unwrap_or(0), "point", "points")),
        "appease" => match find("appeased") {
            Some(e) => format!("{who} spends {} on calming unrest (now {})", n_or_q(a, "amount"), n_or_q(e, "level")),
            None => format!("{who} spends {} on calming unrest", n_or_q(a, "amount")),
        },
        "bank" => match find("banked") {
            Some(e) => format!("{who} banks {} (treasury {})", n_or_q(e, "amount"), n_or_q(e, "treasury")),
            None => format!("{who} banks the rest"),
        },
        "embark" => {
            let n = find("embarked").and_then(|e| num(e, "count")).unwrap_or(0);
            format!("{who}: {} embarks with {}", nm.marshal(a, "marshal"), plural(n, "unit", "units"))
        }
        "load_units" => format!(
            "{who} loads {} from {} onto ship #{}",
            kinds_text(a.get("units")),
            nm.terr(a, "from"),
            n_or_q(a, "ship")
        ),
        "move_group" => {
            let moved: Vec<&Value> = evs.iter().filter(|e| e.get("kind").and_then(Value::as_str) == Some("ship_moved")).collect();
            let from = moved.first().map(|e| format!("from {} ", nm.sea(e, "from"))).unwrap_or_default();
            format!("{who} sails {} {from}to {}", plural(moved.len().max(1) as u64, "ship", "ships"), nm.sea(a, "to"))
        }
        "join_group" => format!("{who} groups ship #{} with #{}", n_or_q(a, "ship"), n_or_q(a, "into")),
        "split_ship" => format!("{who} splits ship #{} off its group", n_or_q(a, "ship")),
        "unload_group" => match (find("landing_started"), find("unloaded")) {
            (Some(l), _) => format!("{who} lands {} on {}", plural(num(l, "count").unwrap_or(0), "unit", "units"), nm.terr(a, "to")),
            (None, Some(_)) => {
                let n: u64 = evs
                    .iter()
                    .filter(|e| e.get("kind").and_then(Value::as_str) == Some("unloaded"))
                    .map(|e| num(e, "count").unwrap_or(0))
                    .sum();
                format!("{who} unloads {} onto {}", plural(n, "unit", "units"), nm.terr(a, "to"))
            }
            _ => format!("{who} unloads onto {}", nm.terr(a, "to")),
        },
        "end_turn" => format!("{who} ends turn"),
        "march_army" => {
            let to = nm.terr(a, "to");
            let fought = find("battle").is_some() || find("army_battle").is_some();
            format!("{who}: {} {} {to}", nm.marshal(a, "marshal"), if fought { "attacks" } else { "marches to" })
        }
        "level_up" => format!(
            "{who}: {} levels up {}",
            nm.marshal(a, "marshal"),
            a.get("skill").and_then(Value::as_str).unwrap_or("?")
        ),
        "join_battle" => match find("army_joined") {
            Some(e) => format!(
                "{who}: {} marches to the guns from {} (+{}){}",
                nm.marshal(a, "marshal"),
                nm.terr(e, "from"),
                n_or_q(e, "count"),
                if find("battle").is_some() { "; the battle begins" } else { "" }
            ),
            None => format!("{who}: {} joins the battle", nm.marshal(a, "marshal")),
        },
        "continue_battle" => format!("{who} fights on"),
        "retreat_battle" => format!("{who} retreats"),
        "build" => format!(
            "{who} builds a {} in {}",
            a.get("ship_kind").and_then(Value::as_str).unwrap_or("ship"),
            nm.sea(a, "zone")
        ),
        "load" => {
            let n = find("loaded").and_then(|e| num(e, "count")).or(num(a, "count")).unwrap_or(0);
            format!("{who} loads {} from {} onto ship #{}", plural(n, "army", "armies"), nm.terr(a, "from"), n_or_q(a, "ship"))
        }
        "move_ship" => {
            let from = find("ship_moved").map(|e| format!("from {} ", nm.sea(e, "from"))).unwrap_or_default();
            format!("{who} sails ship #{} {from}to {}", n_or_q(a, "ship"), nm.sea(a, "to"))
        }
        "unload" if find("landing_started").is_some() => {
            let l = find("landing_started").unwrap();
            format!("{who} lands {} on {}", plural(num(l, "count").unwrap_or(0), "unit", "units"), nm.terr(a, "to"))
        }
        "unload" => match (find("landed"), find("unloaded")) {
            (Some(l), _) => format!(
                "{who} lands {} on {} from ship #{}",
                plural(num(l, "count").unwrap_or(0), "army", "armies"),
                nm.terr(a, "to"),
                n_or_q(a, "ship")
            ),
            (None, Some(u)) => format!(
                "{who} unloads {} onto {} from ship #{}",
                plural(num(u, "count").unwrap_or(0), "army", "armies"),
                nm.terr(a, "to"),
                n_or_q(a, "ship")
            ),
            _ => format!("{who} unloads ship #{} onto {}", n_or_q(a, "ship"), nm.terr(a, "to")),
        },
        // Diplomacy round.
        "offer" => format!("{who} offers {} a {}", nm.player(a, "to"), deal_text(a)),
        "respond" => {
            let yes = a.get("accept").and_then(Value::as_bool) == Some(true);
            let ans = find("offer_answered");
            let until = ans.filter(|e| e.get("accepted").and_then(Value::as_bool) == Some(true)).and_then(|e| num(e, "until"));
            let counter = ans.and_then(|e| e.get("counter")).and_then(Value::as_bool) == Some(true);
            format!(
                "{who} {} {}'s {}{}",
                if yes { "accepts" } else { "rejects" },
                nm.player(a, "from"),
                if counter { "counter" } else { "offer" },
                until.map(|u| format!(" (until round {u})")).unwrap_or_default()
            )
        }
        "counter" => format!(
            "{who} counters {}'s offer: a {}",
            nm.player(a, "from"),
            deal_text(a)
        ),
        "access_end" => {
            let stay = a.get("stay").and_then(Value::as_bool) == Some(true);
            match find("stayed_regardless") {
                Some(e) if stay => {
                    let won = e.get("won").and_then(Value::as_bool) == Some(true);
                    let tot = |k: &str| e.get(k).and_then(Value::as_array).map_or(0, |v| v.iter().filter_map(Value::as_u64).sum::<u64>());
                    format!(
                        "{who}: {} stays in {} regardless, breaking with {} (lost {}, killed {}){}",
                        nm.marshal(a, "marshal"),
                        nm.terr(e, "territory"),
                        nm.player(e, "host"),
                        tot("attacker_losses"),
                        tot("defender_losses"),
                        if won { format!(" and takes {}", nm.terr(e, "territory")) } else { "; the army is destroyed".into() }
                    )
                }
                _ => format!("{who}: {} {}", nm.marshal(a, "marshal"), if stay { "stays regardless" } else { "respects the end of access" }),
            }
        }
        "break_treaty" => match find("treaty_broken") {
            Some(e) => format!("{who} breaks its treaties with {} (unrest +{}, now {})", nm.player(a, "with"), n_or_q(e, "unrest"), n_or_q(e, "level")),
            None => format!("{who} breaks its treaties with {}", nm.player(a, "with")),
        },
        "march_through" => {
            let fought = find("battle").is_some() || find("army_battle").is_some();
            format!(
                "{who}: {} marches through {} and {} {}",
                nm.marshal(a, "marshal"),
                nm.terr(a, "via"),
                if fought { "attacks" } else { "on to" },
                nm.terr(a, "to")
            )
        }
        other => format!("{who} {}", other.replace('_', " ")),
    }
}
