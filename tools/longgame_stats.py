#!/usr/bin/env python3
"""Why Europe games reach the round limit (docs/notes.md, "Europe 1805: long games").

Usage: tools/longgame_stats.py LOG_DIR_OR_FILES... [--at ROUND] [--out FILE]

Over all games, by round bucket: territories conquered per round (all, and major on major),
attack targets per major turn, the share of major-major land borders under a treaty (peace,
access or trade), idle armies (marshals of 3+ units that ended a major's turn unmoved, and how
many of those stood next to a territory they could attack); VP standings at round --at (30)
for games still running then (leader's VP, gap to the victory threshold, majors alive);
Britain: landings on its home attempted and won, by nation; fleets in the Channel at round
end (who holds it); naval play per nation: transports built, landings, marshal embarkations,
marshals lost at sea; the place score by agent when the field is mixed.
"""
import json
import os
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(__file__))
from logio import open_log  # noqa: E402
from europe_stats import files, adjacency  # noqa: E402

BUCKETS = [(1, 5), (6, 10), (11, 15), (16, 20), (21, 25), (26, 30), (31, 40), (41, 50), (51, 60)]
CHANNEL = 2


def bucket(r):
    for i, (a, b) in enumerate(BUCKETS):
        if a <= r <= b:
            return i
    return None


def game(path, at):
    adj = adjacency()
    g = {"conq": Counter(), "conq_major": Counter(), "rounds_seen": Counter(), "targets": Counter(),
         "major_turns": Counter(), "peace_num": Counter(), "peace_den": Counter(), "idle": Counter(),
         "idle_front": Counter(), "armies_end": Counter(), "brit_land": Counter(), "brit_won": Counter(),
         "transports": Counter(), "landings": Counter(), "landings_won": Counter(), "embark": Counter(),
         "lost_at_sea": Counter(), "channel": Counter(), "deals": Counter(), "stay": Counter(), "ag_idle": Counter(), "ag_front": Counter(),
         "ag_armies": Counter(), "ag_targets": Counter(), "ag_turns": Counter(), "ag_late_targets": Counter(), "ag_late_turns": Counter(), "vp_at": None, "alive_at": None, "agents": []}
    ships = {}
    treaties = {}  # frozenset pair -> until round
    owner = None
    major = []
    names = []
    cur_round = 0
    turn_targets = set()
    brit_target = False
    alive_now = None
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
                g["names"] = names
                g["major"] = major
                g["vp_threshold"] = v.get("victory_vp", 0)
                g["cities"] = [c["territory"] for c in v.get("victory_cities", [])]
                alive_now = [True] * len(owner)
                britain = names.index("Britain") if "Britain" in names else None
                g["brit_home"] = {i for i, o in enumerate(owner) if o == britain}
                for s in v.get("ships", []):
                    ships[s["id"]] = [s["owner"], s["zone"], s["kind"]]
                for tr in (v.get("politics") or {}).get("treaties", []):
                    a, b = tr["players"]
                    treaties[frozenset((a, b))] = tr["rounds"]
            elif t == "action":
                p = v["player"]
                r = v["round"]
                cur_round = r
                for e in v["events"]:
                    k = e["kind"]
                    if k == "army_moved" and owner[e["to"]] != e["player"] and not any(x["kind"] == "conquered" for x in v["events"]):
                        g["stay"]["stays"] += 1
                        g["stay"][("stay_by", e["player"])] += 1
                    elif k == "army_expelled":
                        g["stay"]["expelled"] += 1
                        if e.get("to") is None:
                            g["stay"]["disbanded"] += 1
                    elif k == "overstay":
                        g["stay"]["overstay"] += 1
                        g["stay"]["overstay_unrest"] += e.get("unrest", 0)
                        if e.get("beta"):
                            g["stay"]["over_limit"] += 1
                    if k == "conquered":
                        bi = bucket(r)
                        if bi is not None:
                            g["conq"][bi] += 1
                            prev = e.get("previous_owner")
                            if prev is not None and prev < len(major) and major[prev] and major[e["player"]]:
                                g["conq_major"][bi] += 1
                        owner[e["to"]] = e["player"]
                    elif k == "uprising" and e.get("taken"):
                        owner[e["territory"]] = e["rebels"]
                    elif k == "revolt":
                        owner[e["territory"]] = e["rebels"]
                    elif k == "liberated":
                        owner[e["territory"]] = e["player"]
                    elif k == "battle":
                        if not e.get("landing") and owner[e["to"]] != p:
                            turn_targets.add(e["to"])
                    elif k == "landing_started":
                        turn_targets.add(e["to"])
                        g["landings"][e["player"]] += 1
                        brit_target = e["to"] in g["brit_home"] and names[e.get("previous_owner", 0)] == "Britain"
                        if brit_target:
                            g["brit_land"][e["player"]] += 1
                    elif k == "landing_ended":
                        if e.get("conquered"):
                            g["landings_won"][e["player"]] += 1
                            if brit_target:
                                g["brit_won"][e["player"]] += 1
                    elif k == "ship_built":
                        ships[e["ship"]] = [e["player"], e["zone"], e["ship_kind"]]
                        if e["ship_kind"] == "transport":
                            g["transports"][e["player"]] += 1
                    elif k == "ship_moved":
                        if e["ship"] in ships:
                            ships[e["ship"]][1] = e["to"]
                    elif k == "ship_sunk":
                        ships.pop(e["ship"], None)
                    elif k == "embarked":
                        g["embark"][e["player"]] += 1
                    elif k == "marshal_lost_at_sea":
                        g["lost_at_sea"][e["player"]] += 1
                    elif k == "offer_answered":
                        vp = Counter(owner[c] for c in g["cities"])
                        top = max(vp[q] for q in range(len(major)) if major[q] and alive_now[q])
                        for side in (e["player"], e["from"]):
                            tag = "leader" if vp[side] == top else "other"
                            g["deals"][(tag, e["accepted"])] += 1
                            if vp[side] >= 7:
                                g["deals"][("vp7", e["accepted"])] += 1
                    if k == "offer_answered" and e.get("accepted"):
                        key = frozenset((e["player"], e["from"]))
                        treaties[key] = max(treaties.get(key, 0), e.get("until", 0))
                    if k == "treaty_broken":
                        treaties.pop(frozenset((e["player"], e["with"])), None)
            elif t == "turn_end":
                alive_now = v["alive"]
                p = v["player"]
                r = v["round"]
                bi = bucket(r)
                alive = v["alive"]
                if bi is not None and p < len(major) and major[p]:
                    g["major_turns"][bi] += 1
                    g["targets"][bi] += len(turn_targets)
                    g["ag_targets"][p] += len(turn_targets)
                    g["ag_turns"][p] += 1
                    if r > 20:
                        g["ag_late_targets"][p] += len(turn_targets)
                        g["ag_late_turns"][p] += 1
                    for m in v.get("marshals", []):
                        if m["owner"] != p or m.get("away") or m.get("territory") is None or m["units"] < 3:
                            continue
                        g["armies_end"][bi] += 1
                        g["ag_armies"][p] += 1
                        if m.get("moves_left", 0) >= m.get("movement", 1):
                            g["idle"][bi] += 1
                            g["ag_idle"][p] += 1
                            tt = m["territory"]
                            if any(owner[u] != p and not (owner[u] < len(major) and major[owner[u]]
                                   and treaties.get(frozenset((p, owner[u])), 0) >= r) for u in adj[tt]):
                                g["idle_front"][bi] += 1
                                g["ag_front"][p] += 1
                turn_targets = set()
                # Round end: the last living seat's turn (any seat with a higher index dead).
                if all(not alive[q] for q in range(p + 1, len(alive))):
                    if bi is not None:
                        g["rounds_seen"][bi] += 1
                        num = den = 0
                        for a in range(len(owner)):
                            oa = owner[a]
                            if oa >= len(major) or not major[oa]:
                                continue
                            for b in adj[a]:
                                ob = owner[b]
                                if b < a or ob == oa or ob >= len(major) or not major[ob]:
                                    continue
                                den += 1
                                if treaties.get(frozenset((oa, ob)), 0) >= r:
                                    num += 1
                        g["peace_num"][bi] += num
                        g["peace_den"][bi] += den
                        zone_owners = {s[0] for s in ships.values() if s[1] == CHANNEL and s[2] == "fleet"}
                        holder = "none" if not zone_owners else (names[next(iter(zone_owners))] if len(zone_owners) == 1 else "contested")
                        g["channel"][holder] += 1
                    if r == at:
                        g["vp_at"] = Counter(owner[c] for c in g["cities"])
                        g["alive_at"] = [q for q in range(len(alive)) if alive[q] and q < len(major) and major[q]]
                        g["peace_at"] = (num, den)
            elif t == "result":
                g["result"] = v
    return g


def main():
    args = sys.argv[1:]
    out = None
    at = 30
    if "--out" in args:
        i = args.index("--out")
        out = args[i + 1]
        del args[i:i + 2]
    if "--at" in args:
        i = args.index("--at")
        at = int(args[i + 1])
        del args[i:i + 2]
    games = [game(p, at) for p in files(args)]
    games = [g for g in games if "result" in g]
    G = len(games)
    lines = []
    w = lines.append
    names = games[0]["names"]
    major = games[0]["major"]
    majors = [i for i, m in enumerate(major) if m]
    thr = games[0]["vp_threshold"]
    tl = sum(1 for g in games if g["result"]["reason"] == "turn_limit")
    w(f"games: {G}; turn limit {tl} ({100 * tl / G:.0f}%); rounds mean {sum(g['result']['rounds'] for g in games) / G:.1f}")
    wins = Counter(names[g["result"]["winner"]] for g in games if g["result"].get("winner") is not None)
    w("winners: " + ", ".join(f"{n} {c}" for n, c in wins.most_common()))
    w("by round bucket (per round seen / per major turn):")
    w("  rounds    games  conq/rd  maj-conq/rd  targets/turn  treaty-border%  idle-armies%  idle-at-front%")
    for i, (a, b) in enumerate(BUCKETS):
        rs = sum(g["rounds_seen"][i] for g in games)
        if rs == 0:
            continue
        mt = sum(g["major_turns"][i] for g in games) or 1
        ae = sum(g["armies_end"][i] for g in games) or 1
        ngames = sum(1 for g in games if g["rounds_seen"][i])
        conq = sum(g["conq"][i] for g in games) / rs
        cm = sum(g["conq_major"][i] for g in games) / rs
        tg = sum(g["targets"][i] for g in games) / mt
        pn = sum(g["peace_num"][i] for g in games)
        pd = sum(g["peace_den"][i] for g in games) or 1
        idle = sum(g["idle"][i] for g in games)
        idlef = sum(g["idle_front"][i] for g in games)
        w(f"  {a:>2}-{b:<3}   {ngames:>5}  {conq:7.2f}  {cm:11.2f}  {tg:12.2f}  {100 * pn / pd:14.0f}  {100 * idle / ae:12.0f}  {100 * idlef / ae:14.0f}")
    at_games = [g for g in games if g["vp_at"] is not None]
    if at_games:
        n = len(at_games)
        lead = [max(g["vp_at"][q] for q in majors) for g in at_games]
        second = [sorted((g["vp_at"][q] for q in majors), reverse=True)[1] for g in at_games]
        w(f"at the end of round {at}: games still running {n}")
        w(f"  leader VP mean {sum(lead) / n:.2f} (threshold {thr}); gap to threshold mean {sum(thr - x for x in lead) / n:.2f}; "
          f"distribution of leader VP: " + ", ".join(f"{k}:{c}" for k, c in sorted(Counter(lead).items())))
        w(f"  second VP mean {sum(second) / n:.2f}; leader - second mean {sum(a - b for a, b in zip(lead, second)) / n:.2f}")
        w(f"  majors alive mean {sum(len(g['alive_at']) for g in at_games) / n:.2f}")
        w("  VP mean by nation: " + ", ".join(f"{names[q]} {sum(g['vp_at'][q] for g in at_games) / n:.2f}" for q in majors))
        ld = Counter()
        for g in at_games:
            m = max(g["vp_at"][q] for q in majors)
            for q in majors:
                if g["vp_at"][q] == m:
                    ld[names[q]] += 1
        w("  leader (ties count for each): " + ", ".join(f"{k} {c}" for k, c in ld.most_common()))
        pa = sum(g["peace_at"][0] for g in at_games)
        pdn = sum(g["peace_at"][1] for g in at_games) or 1
        w(f"  major-major borders under a treaty: {100 * pa / pdn:.0f}%")
        free = [sum(c for o, c in g["vp_at"].items() if o not in majors) for g in at_games]
        w(f"  victory cities held by minors or rebels mean {sum(free) / n:.2f}")
    w("Britain: landings on its home per game by nation (attempted/won): " + ", ".join(
        f"{names[q]} {sum(g['brit_land'][q] for g in games) / G:.2f}/{sum(g['brit_won'][q] for g in games) / G:.2f}" for q in majors if q != names.index("Britain")))
    inv = sum(1 for g in games if sum(g["brit_won"].values()))
    att = sum(1 for g in games if sum(g["brit_land"].values()))
    w(f"  games with a landing on Britain attempted {100 * att / G:.0f}%, won {100 * inv / G:.0f}%")
    ch = Counter()
    for g in games:
        ch.update(g["channel"])
    tot = sum(ch.values()) or 1
    w("  Channel fleets at round end (share of rounds): " + ", ".join(f"{k} {100 * c / tot:.0f}%" for k, c in ch.most_common()))
    w("naval per game by nation (transports built / landings / won / embarkations / marshals lost at sea):")
    for q in majors:
        w(f"  {names[q]:<9} {sum(g['transports'][q] for g in games) / G:5.2f} / {sum(g['landings'][q] for g in games) / G:5.2f} / "
          f"{sum(g['landings_won'][q] for g in games) / G:5.2f} / {sum(g['embark'][q] for g in games) / G:5.2f} / {sum(g['lost_at_sea'][q] for g in games) / G:5.2f}")
    dl = Counter()
    for g in games:
        dl.update(g["deals"])
    w("offers answered per game, counted per side (accepted/refused): VP leader " + f"{dl[('leader', True)] / G:.2f}/{dl[('leader', False)] / G:.2f}, "
      f"others {dl[('other', True)] / G:.2f}/{dl[('other', False)] / G:.2f}, a side with 7+ VP {dl[('vp7', True)] / G:.2f}/{dl[('vp7', False)] / G:.2f}")
    st = Counter()
    for g in games:
        st.update(g["stay"])
    if st["stays"] or st["expelled"]:
        w(f"standing access per game: stays (marches ending as a guest) {st['stays'] / G:.2f} (" + ", ".join(
            f"{names[q]} {st[('stay_by', q)] / G:.2f}" for q in majors) + f"), overstay turns {st['overstay'] / G:.2f} (over the limit {st['over_limit'] / G:.2f}, unrest {st['overstay_unrest'] / G:.2f}), "
          f"expelled {st['expelled'] / G:.2f} (disbanded {st['disbanded'] / G:.2f})")
    agents = sorted({a for g in games for a in g["agents"][:len(major)]})
    if len(agents) > 1:
        sc = defaultdict(list)
        for g in games:
            pl = g["result"]["placements"]
            for place, q in enumerate(pl):
                sc[g["agents"][q]].append((len(pl) - 1 - place) / (len(pl) - 1))
        w("place score by agent: " + ", ".join(f"{a} {sum(v) / len(v):.3f}" for a, v in sorted(sc.items())))
        wa = Counter(g["agents"][g["result"]["winner"]] for g in games if g["result"].get("winner") is not None)
        w("wins by agent: " + ", ".join(f"{a} {c}" for a, c in wa.most_common()))
        lt = defaultdict(lambda: Counter())
        for g in games:
            for q in majors:
                lt[g["agents"][q]]["landings"] += g["landings"][q]
                lt[g["agents"][q]]["transports"] += g["transports"][q]
                lt[g["agents"][q]]["lost"] += g["lost_at_sea"][q]
                lt[g["agents"][q]]["seats"] += 1
        ac = defaultdict(Counter)
        for g in games:
            for q in majors:
                a = g["agents"][q]
                for k in ("ag_idle", "ag_front", "ag_armies", "ag_targets", "ag_turns", "ag_late_targets", "ag_late_turns"):
                    ac[a][k] += g[k][q]
        w("by agent: attack targets per turn (all / rounds 21+), idle armies % (all / at a front): " + ", ".join(
            f"{a} {c['ag_targets'] / max(1, c['ag_turns']):.2f}/{c['ag_late_targets'] / max(1, c['ag_late_turns']):.2f}, "
            f"{100 * c['ag_idle'] / max(1, c['ag_armies']):.0f}%/{100 * c['ag_front'] / max(1, c['ag_armies']):.0f}%" for a, c in sorted(ac.items())))
        w("naval by agent per seat-game (transports / landings / lost at sea): " + ", ".join(
            f"{a} {c['transports'] / c['seats']:.2f}/{c['landings'] / c['seats']:.2f}/{c['lost'] / c['seats']:.2f}" for a, c in sorted(lt.items())))
    text = "\n".join(lines)
    print(text)
    if out:
        open(out, "w").write(text + "\n")


if __name__ == "__main__":
    main()
