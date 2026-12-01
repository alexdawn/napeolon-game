#!/usr/bin/env python3
"""Landings and the treasury on the Europe 1805 scenario (docs/europe.md, phase 4).

Usage: tools/landing_stats.py LOG_DIR_OR_FILES... [--out summary.txt]

Per 100 games: games where a major power attempted a landing on a British home territory, and
games where one succeeded; landings in general (attempted, won, marshal-led, by nation);
embarkations; marshals lost at sea; and with the treasury rule, points banked per nation and
game. Reads both landing forms: `landing_started`/`landing_ended` (phase 4 battle landings)
and the older one-shot `landed`.
"""
import json
import os
import sys
from collections import Counter

sys.path.insert(0, os.path.dirname(__file__))
from logio import open_log  # noqa: E402
from europe_stats import files  # noqa: E402


def game(path):
    g = Counter()
    by_nation = Counter()
    banked = Counter()
    with open_log(path) as f:
        for line in f:
            v = json.loads(line)
            t = v["type"]
            if t == "setup":
                owner = list(v["owner"])
                nations = v.get("nations") or []
                minor = [bool(n.get("minor")) for n in nations]
                names = [n["name"] for n in nations]
                britain = names.index("Britain") if "Britain" in names else None
                home_b = {ter for ter, o in enumerate(owner) if o == britain}
            elif t == "action":
                pending = None
                for e in v["events"]:
                    k = e["kind"]
                    if k == "conquered":
                        owner[e["to"]] = e["player"]
                    if k in ("landing_started", "landed"):
                        p, to = e["player"], e["to"]
                        if minor[p]:
                            continue
                        g["landings"] += 1
                        by_nation[names[p]] += 1
                        marshal = bool(e.get("marshals"))
                        g["marshal_landings"] += marshal
                        brit = to in home_b and p != britain
                        g["brit_attempts"] += brit
                        if brit:
                            g["brit_attempted"] = 1
                            g["brit_marshal_attempts"] += marshal
                        if k == "landed":
                            if e["conquered"]:
                                g["landings_won"] += 1
                                if brit:
                                    g["brit_succeeded"] = 1
                                    g["brit_wins"] += 1
                                owner[to] = p
                        else:
                            pending = (brit, marshal)
                    elif k == "landing_ended" and pending is not None:
                        brit, marshal = pending
                        if e["conquered"]:
                            g["landings_won"] += 1
                            g["marshal_landings_won"] += marshal
                            if brit:
                                g["brit_succeeded"] = 1
                                g["brit_wins"] += 1
                        pending = None
                    elif k == "embarked":
                        g["embarked"] += 1
                    elif k == "marshal_lost_at_sea":
                        g["lost_at_sea"] += 1
                    elif k == "banked" and not minor[e["player"]]:
                        banked[names[e["player"]]] += e["amount"]
                        g["banks"] += 1
    return g, by_nation, banked


def main(argv):
    out = None
    if "--out" in argv:
        i = argv.index("--out")
        out = argv[i + 1]
        argv = argv[:i] + argv[i + 2:]
    tot, nat, bank = Counter(), Counter(), Counter()
    n = 0
    for p in files(argv):
        g, b, k = game(p)
        tot.update(g)
        nat.update(b)
        bank.update(k)
        n += 1
    if n == 0:
        print("no logs")
        return
    per = lambda x: 100.0 * tot[x] / n  # noqa: E731
    lines = [
        f"games: {n}",
        f"Britain: landing attempted in {per('brit_attempted'):.1f} per 100 games, succeeded in {per('brit_succeeded'):.1f} "
        f"(landings on Britain {tot['brit_attempts'] / n:.2f}/game, won {tot['brit_wins'] / n:.2f}, marshal-led {tot['brit_marshal_attempts'] / n:.2f})",
        f"landings by majors per game: {tot['landings'] / n:.2f}, won {tot['landings_won'] / n:.2f}; marshal-led {tot['marshal_landings'] / n:.2f}, "
        f"won {tot['marshal_landings_won'] / n:.2f}; embarked {tot['embarked'] / n:.2f}, marshals lost at sea {tot['lost_at_sea'] / n:.2f}",
        "landings per game by nation: " + ", ".join(f"{k} {v / n:.2f}" for k, v in nat.most_common()),
    ]
    if tot["banks"]:
        lines.append(f"treasury: banks per game {tot['banks'] / n:.2f}; points banked per game: " + ", ".join(f"{k} {v / n:.1f}" for k, v in bank.most_common()))
    text = "\n".join(lines)
    print(text)
    if out:
        with open(out, "w") as f:
            f.write(text + "\n")


if __name__ == "__main__":
    main(sys.argv[1:])
