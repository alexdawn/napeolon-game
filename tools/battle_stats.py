#!/usr/bin/env python3
"""Battle-rules round measurements (docs/notes.md, "Europe 1805: battle rules").

Usage: tools/battle_stats.py RUN_DIR... [--md] [--json OUT]

Per run directory (its logs/ holding .jsonl or .jsonl.gz game logs): per-nation place score
((n-1-place)/(n-1) over the major seats) with its standard error over games, share of games at
the round limit, mean rounds, the leader's VP at the end of round 30 (games still running then),
the VP pace (mean of the leader's VP at the end of rounds 10 and 20), conquests per game; battle
statistics by engagement kind (army battle, garrison attack, landing): engagements per game,
attacker win rate, attacker/defender losses ratio, retreats; naval: landings per game, landings
on Britain (games attempted / won), British fleets holding the Channel at round ends.

An engagement starts with the action that opens it (`march_army` / `march_through` into an
enemy, `attack`, `blitz`, `unload` onto an enemy coast) and ends when its player's next action
is no longer in the `join` / `battle` phase (or `occupy`). It is won if a `conquered` (or a won
`landing_ended`) event for its target falls inside it. Losses: `battle` events, `army_losses`
and `pursuit` (by whose units they are).
"""
import json
import math
import multiprocessing
import os
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(__file__))
from logio import open_log  # noqa: E402
from europe_stats import files  # noqa: E402

CHANNEL = 2
START = {"march_army": "army", "march_through": "army", "attack": "garrison", "blitz": "garrison", "unload": "landing"}
KINDS = ["army", "garrison", "landing"]


def game(path):
    g = {"eng": defaultdict(Counter), "vp": {}, "channel": Counter(), "landings": 0, "brit_try": 0, "brit_won": 0,
         "conq": 0, "rounds_seen": 0}
    owner = names = major = cities = None
    ships = {}
    eng = None
    brit = None
    brit_home = set()

    def close():
        nonlocal eng
        if eng is not None and eng["battle"]:
            c = g["eng"][eng["kind"]]
            c["n"] += 1
            c["won"] += eng["won"]
            c["al"] += eng["al"]
            c["dl"] += eng["dl"]
            c["rounds"] += eng["rounds"]
            c["att_retreat"] += eng["att_retreat"]
            c["def_retreat"] += eng["def_retreat"]
            if eng["kind"] == "landing":
                g["landings"] += 1
                if eng["to"] in brit_home and eng["prev"] == brit:
                    g["brit_try"] = 1
                    g["brit_won"] = max(g["brit_won"], eng["won"])
        eng = None

    with open_log(path) as f:
        for line in f:
            v = json.loads(line)
            t = v["type"]
            if t == "header":
                g["agents"] = [p.get("name", p.get("agent", "?")).split("#")[0] for p in v["players"]]
            elif t == "setup":
                owner = list(v["owner"])
                nations = v.get("nations") or []
                names = [n["name"] for n in nations]
                major = [not n.get("minor") and not n.get("rebels") for n in nations]
                cities = [c["territory"] for c in v.get("victory_cities", [])]
                brit = names.index("Britain") if "Britain" in names else None
                brit_home = {i for i, o in enumerate(owner) if o == brit}
                for s in v.get("ships", []):
                    ships[s["id"]] = [s["owner"], s["zone"], s["kind"]]
                g["names"], g["major"] = names, major
            if t in ("action", "turn_end"):
                r = v.get("round")
                lr = g.get("_last_round")
                if r is not None and lr is not None and r != lr:
                    record(g, lr, owner, cities, ships, major)
                if r is not None:
                    g["_last_round"] = r
            if t == "action":
                p = v["player"]
                a = v["action"]
                k = a["kind"]
                if eng is not None and (p != eng["p"] or v["phase"] not in ("join", "battle")):
                    close()
                if k in START and eng is None:
                    to = a.get("to")
                    eng = {"kind": START[k], "p": p, "to": to, "prev": owner[to] if to is not None else None, "won": 0,
                           "al": 0, "dl": 0, "rounds": 0, "att_retreat": 0, "def_retreat": 0, "battle": False}
                for e in v["events"]:
                    ek = e["kind"]
                    if eng is not None:
                        if ek == "battle":
                            eng["battle"] = True
                            eng["rounds"] += 1
                            eng["al"] += e["attacker_losses"]
                            eng["dl"] += e["defender_losses"]
                            if e.get("landing"):
                                eng["kind"] = "landing"
                        elif ek in ("army_losses", "pursuit"):
                            if e["player"] == eng["p"]:
                                eng["al"] += e["count"]
                            else:
                                eng["dl"] += e["count"]
                        elif ek == "retreat":
                            eng["att_retreat" if e["attacker"] else "def_retreat"] += 1
                        elif ek == "landing_started":
                            eng["kind"] = "landing"
                            eng["battle"] = True
                            eng["to"] = e["to"]
                            eng["prev"] = owner[e["to"]]
                        elif ek == "army_battle":
                            eng["battle"] = True
                        elif ek == "conquered" and e["to"] == eng["to"]:
                            eng["won"] = 1
                        elif ek == "landing_ended" and e.get("conquered"):
                            eng["won"] = 1
                    if ek == "conquered":
                        owner[e["to"]] = e["player"]
                        g["conq"] += 1
                    elif ek == "landed" and e.get("conquered"):
                        owner[e["to"]] = e["player"]
                    elif ek == "uprising" and e.get("taken"):
                        owner[e["territory"]] = e["rebels"]
                    elif ek == "revolt":
                        owner[e["territory"]] = e["rebels"]
                    elif ek == "liberated":
                        owner[e["territory"]] = e["player"]
                    elif ek == "ship_built":
                        ships[e["ship"]] = [e["player"], e["zone"], e["ship_kind"]]
                    elif ek == "ship_moved" and e["ship"] in ships:
                        ships[e["ship"]][1] = e["to"]
                    elif ek == "ship_sunk":
                        ships.pop(e["ship"], None)
            elif t == "result":
                close()
                g["result"] = v
                lr = g.get("_last_round")
                if lr is not None and lr not in g["vp"]:
                    record(g, lr, owner, cities, ships, major)
    return g


def record(g, r, owner, cities, ships, major):
    vp = Counter(owner[c] for c in cities)
    g["vp"][r] = max([vp[q] for q in range(len(major)) if major[q]] or [0])
    holders = {s[0] for s in ships.values() if s[1] == CHANNEL and s[2] in ("fleet", "squadron")}
    brit = g["names"].index("Britain") if "Britain" in g["names"] else None
    g["channel"]["rounds"] += 1
    g["channel"]["brit"] += holders == {brit}


def mean_se(xs):
    n = len(xs)
    if n == 0:
        return float("nan"), float("nan")
    m = sum(xs) / n
    if n < 2:
        return m, float("nan")
    var = sum((x - m) ** 2 for x in xs) / (n - 1)
    return m, math.sqrt(var / n)


def summarize(d):
    logs = os.path.join(d, "logs")
    with multiprocessing.Pool(min(8, os.cpu_count() or 1)) as pool:
        games = pool.map(game, list(files([logs if os.path.isdir(logs) else d])), chunksize=8)
    games = [g for g in games if "result" in g]
    G = len(games)
    names, major = games[0]["names"], games[0]["major"]
    majors = [i for i, m in enumerate(major) if m]
    n = len(majors)
    out = {"run": os.path.basename(d.rstrip("/")), "games": G}
    ps = defaultdict(list)
    for g in games:
        pl = g["result"]["placements"]
        for seat in majors:
            ps[names[seat]].append((n - 1 - pl.index(seat)) / (n - 1))
    out["score"] = {k: mean_se(v) for k, v in ps.items()}
    pa = defaultdict(list)
    for g in games:
        pl = g["result"]["placements"]
        for seat in majors:
            pa[g["agents"][seat]].append((n - 1 - pl.index(seat)) / (n - 1))
    out["agents"] = {k: mean_se(v) for k, v in pa.items()}
    out["tl"] = mean_se([g["result"]["reason"] == "turn_limit" for g in games])
    out["rounds"] = mean_se([g["result"]["rounds"] for g in games])
    out["vp30"] = mean_se([g["vp"][30] for g in games if 30 in g["vp"]])
    out["vp10"] = mean_se([g["vp"][10] for g in games if 10 in g["vp"]])
    out["vp20"] = mean_se([g["vp"][20] for g in games if 20 in g["vp"]])
    out["conq"] = mean_se([g["conq"] / g["result"]["rounds"] for g in games])
    for kind in KINDS:
        c = Counter()
        for g in games:
            c.update(g["eng"][kind])
        out[kind] = {"per_game": c["n"] / G, "win": c["won"] / c["n"] if c["n"] else float("nan"),
                     "ratio": c["al"] / c["dl"] if c["dl"] else float("nan"),
                     "rounds": c["rounds"] / c["n"] if c["n"] else float("nan"),
                     "att_retreat": c["att_retreat"] / G, "def_retreat": c["def_retreat"] / G}
    out["landings"] = sum(g["landings"] for g in games) / G
    out["brit_try"] = sum(g["brit_try"] for g in games) / G
    out["brit_won"] = sum(g["brit_won"] for g in games) / G
    ch = Counter()
    for g in games:
        ch.update(g["channel"])
    out["channel"] = ch["brit"] / ch["rounds"] if ch["rounds"] else float("nan")
    out["nations"] = [names[s] for s in majors]
    return out


def fmt(m, se, d=3):
    return f"{m:.{d}f}±{se:.{d}f}".replace("0.", ".")


def main():
    args = sys.argv[1:]
    js = None
    if "--json" in args:
        i = args.index("--json")
        js = args[i + 1]
        del args[i:i + 2]
    rows = [summarize(d) for d in args]
    nat = rows[0]["nations"]
    print("| run | games | TL | rounds | VP@10 | VP@20 | VP@30 | conq/round | " + " | ".join(x[:3] for x in nat) + " |")
    print("|---" * (8 + len(nat)) + "|")
    for r in rows:
        print(f"| {r['run']} | {r['games']} | {r['tl'][0]:.0%}±{r['tl'][1]:.0%} | {r['rounds'][0]:.1f}±{r['rounds'][1]:.1f} | "
              f"{r['vp10'][0]:.2f} | {r['vp20'][0]:.2f} | {r['vp30'][0]:.2f}±{r['vp30'][1]:.2f} | {r['conq'][0]:.2f} | "
              + " | ".join(fmt(*r["score"][x]) for x in nat) + " |")
    print()
    print("| run | army: n/game, att win, loss ratio, rounds | garrison: n/game, att win, ratio, rounds | att / def retreats per game | landings/game | Britain tried / won | Channel British |")
    print("|---|---|---|---|---|---|---|")
    for r in rows:
        a, gk, l = r["army"], r["garrison"], r["landing"]
        print(f"| {r['run']} | {a['per_game']:.1f}, {a['win']:.0%}, {a['ratio']:.2f}, {a['rounds']:.1f} | "
              f"{gk['per_game']:.1f}, {gk['win']:.0%}, {gk['ratio']:.2f}, {gk['rounds']:.1f} | "
              f"{a['att_retreat'] + gk['att_retreat']:.1f} / {a['def_retreat'] + gk['def_retreat']:.1f} | "
              f"{r['landings']:.2f} ({l['win']:.0%} won) | {r['brit_try']:.0%} / {r['brit_won']:.0%} | {r['channel']:.0%} |")
    if any(len(r["agents"]) > 1 for r in rows):
        print()
        print("| run | place score by agent |")
        print("|---|---|")
        for r in rows:
            if len(r["agents"]) > 1:
                print(f"| {r['run']} | " + ", ".join(f"{a} {fmt(*v)}" for a, v in sorted(r["agents"].items())) + " |")
    if js:
        json.dump(rows, open(js, "w"), indent=1)


if __name__ == "__main__":
    main()
