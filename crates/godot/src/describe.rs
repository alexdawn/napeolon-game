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

fn kinds_text(k: Option<&Value>) -> String {
    let Some(a) = k.and_then(Value::as_array) else { return "?".into() };
    let parts: Vec<String> = a
        .iter()
        .zip(["i", "c", "a"])
        .filter_map(|(n, l)| n.as_u64().filter(|&n| n > 0).map(|n| format!("{n}{l}")))
        .collect();
    if parts.is_empty() {
        "0".into()
    } else {
        parts.join(" ")
    }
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

pub fn describe(st: &Step, r: &Replay) -> String {
    let nm = Namer(r);
    let a = &st.action;
    let who = r.player_name(st.player as u64);
    let prefix = if st.turn == 0 { "Setup".to_string() } else { format!("Turn {}", st.turn) };
    let evs = &st.events;
    let find = |k: &str| evs.iter().find(|e| e.get("kind").and_then(Value::as_str) == Some(k));
    let kind = a.get("kind").and_then(Value::as_str).unwrap_or("?");
    let body = match kind {
        "place" => format!("{who} places {} on {}", n_or_q(a, "count"), nm.terr(a, "territory")),
        "trade_cards" => match find("cards_traded").and_then(|e| num(e, "armies")) {
            Some(n) => format!("{who} trades cards for {n} armies"),
            None => format!("{who} trades cards"),
        },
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
            Some(e) => format!("{who} reforms ({} points)", n_or_q(e, "cost")),
            None => format!("{who} reforms"),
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
        "join_battle" => format!("{who}: {} joins the battle", nm.marshal(a, "marshal")),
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
        "subsidy" => format!("{who} pays a subsidy of {} to {}", n_or_q(a, "amount"), nm.player(a, "to")),
        "appease" => format!("{who} pays {} to calm domestic unrest", n_or_q(a, "amount")),
        // Diplomacy round.
        "offer" => format!("{who} offers {} a {}", nm.player(a, "to"), deal_text(a)),
        "respond" => {
            let yes = a.get("accept").and_then(Value::as_bool) == Some(true);
            let until = find("offer_answered").filter(|e| e.get("accepted").and_then(Value::as_bool) == Some(true)).and_then(|e| num(e, "until"));
            format!(
                "{who} {} {}'s offer{}",
                if yes { "accepts" } else { "rejects" },
                nm.player(a, "from"),
                until.map(|u| format!(" (until round {u})")).unwrap_or_default()
            )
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
    };
    let mut extras: Vec<String> = Vec::new();
    let mut sunk = 0u64;
    for e in evs {
        match e.get("kind").and_then(Value::as_str).unwrap_or("") {
            "battle" => extras.push(format!("lost {}, killed {}", num(e, "attacker_losses").unwrap_or(0), num(e, "defender_losses").unwrap_or(0))),
            "conquered" => {
                if !matches!(kind, "occupy" | "occupy_units") {
                    extras.push("conquered".into());
                }
                if let Some(city) = nm.city(e, "to") {
                    extras.push(format!("took {city} (VP)"));
                }
            }
            "reformed" if e.get("failed").and_then(Value::as_bool) == Some(true) => extras.push("the reform failed".into()),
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
            "attrition" => extras.push(format!("{} lost {} to attrition on {}", nm.player(e, "player"), n_or_q(e, "count"), nm.terr(e, "territory"))),
            "retreat" => extras.push(format!("{} retreated", nm.player(e, "player"))),
            "unrest" if e.get("passive").and_then(Value::as_bool) == Some(true) => {
                extras.push(format!("{} restless: idle against its rival (unrest {})", nm.player(e, "player"), n_or_q(e, "level")))
            }
            "revolt" => extras.push(format!("revolt in {}", nm.terr(e, "territory"))),
            // Standing access (second diplomacy round).
            "army_expelled" => extras.push(match num(e, "to") {
                Some(_) => format!("{} leaves {} for {} (access over)", nm.marshal(e, "marshal"), nm.terr(e, "from"), nm.terr(e, "to")),
                None => format!("{} disbands in {} (access over)", nm.marshal(e, "marshal"), nm.terr(e, "from")),
            }),
            "overstay" => extras.push(format!(
                "{} overstays in {} (unrest {}{})",
                nm.player(e, "player"),
                nm.terr(e, "territory"),
                n_or_q(e, "level"),
                if e.get("beta").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 { format!(", {} less friendly", nm.player(e, "host")) } else { String::new() }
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
