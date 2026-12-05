#!/usr/bin/env python3
"""Preset round 4 measurements (docs/notes.md, "Europe 1805: preset round 4").

Usage: tools/preset4_stats.py RUN_DIR... [--long] [--md]

Per run directory (logs/ with .jsonl or .jsonl.gz game logs), with standard errors over games:
share of games at the round limit, mean rounds (`result.rounds`, one past the last round
played, as in the earlier tables), the leader's VP at the end of rounds 10, 20 and
30 (games still running), and per major nation the mean place score ((n-1-place)/(n-1)), the
outright win rate (sudden death or conquest) and the share of first places (any game end). The
place score by agent in a mixed field.

--long adds, for long games (a high round limit): the round a winner appeared (median and
quartiles over all games, a game without a winner counting as later than any), the share with
no winner by rounds 30, 45, 60 and 100, the winners by nation (and agent), and the leader's VP
at the end of rounds 10..100 (mean over games still running, with their count).
--md prints the summary rows as markdown tables.
"""
import math
import multiprocessing
import os
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(__file__))
from battle_stats import game, mean_se  # noqa: E402
from europe_stats import files  # noqa: E402

NAT = ["France", "Britain", "Austria", "Prussia", "Russia", "Spain", "Ottomans"]
SHORT = {"France": "Fra", "Britain": "Bri", "Austria": "Aus", "Prussia": "Pru", "Russia": "Rus", "Spain": "Spa",
         "Ottomans": "Ott"}


def load(d):
    logs = os.path.join(d, "logs")
    with multiprocessing.Pool(min(12, os.cpu_count() or 1)) as pool:
        games = pool.map(game, list(files([logs if os.path.isdir(logs) else d])), chunksize=4)
    return [g for g in games if "result" in g]


def summarize(d):
    games = load(d)
    names, major = games[0]["names"], games[0]["major"]
    majors = [i for i, m in enumerate(major) if m]
    n = len(majors)
    out = {"run": os.path.basename(d.rstrip("/")), "games": len(games)}
    place, win, first = defaultdict(list), defaultdict(list), defaultdict(list)
    pa = defaultdict(list)
    for g in games:
        r = g["result"]
        pl = r["placements"]
        for seat in majors:
            nm = names[seat]
            ps = (n - 1 - pl.index(seat)) / (n - 1)
            place[nm].append(ps)
            win[nm].append(1.0 if r.get("winner") == seat and r["reason"] != "turn_limit" else 0.0)
            first[nm].append(1.0 if pl[0] == seat else 0.0)
            pa[g["agents"][seat]].append(ps)
    out["place"] = {k: mean_se(v) for k, v in place.items()}
    out["win"] = {k: mean_se(v) for k, v in win.items()}
    out["first"] = {k: mean_se(v) for k, v in first.items()}
    out["agents"] = {k: mean_se(v) for k, v in pa.items()}
    out["tl"] = mean_se([g["result"]["reason"] == "turn_limit" for g in games])
    out["rounds"] = mean_se([g["result"]["rounds"] for g in games])
    for r in (10, 20, 30):
        out[f"vp{r}"] = mean_se([g["vp"][r] for g in games if r in g["vp"]])
    out["games_raw"] = games
    out["names"] = names
    return out


def won_round(g):
    """The round at whose end the winner appeared (`result.rounds` counts one past it)."""
    r = g["result"]
    return r["rounds"] - 1 if r["reason"] != "turn_limit" and r.get("winner") is not None else None


def quantile(xs, q):
    """xs sorted, None (no winner) last; returns None when the quantile has no winner."""
    k = min(len(xs) - 1, max(0, int(math.ceil(q * len(xs))) - 1))
    return xs[k]


def long_report(o):
    games, names = o["games_raw"], o["names"]
    G = len(games)
    wr = sorted((won_round(g) for g in games), key=lambda x: (x is None, x or 0))
    fmt = lambda x: "no winner" if x is None else str(x)  # noqa: E731
    print(f"  round of the winner: Q1 {fmt(quantile(wr, .25))}, median {fmt(quantile(wr, .5))}, "
          f"Q3 {fmt(quantile(wr, .75))}; decided games {sum(x is not None for x in wr)}/{G}")
    for lim in (30, 45, 60, 100):
        p = [0.0 if (x is not None and x <= lim) else 1.0 for x in wr]
        m, se = mean_se(p)
        print(f"  no winner by round {lim}: {m:.0%} ± {se:.0%}")
    c = Counter(names[g["result"]["winner"]] for g in games if won_round(g) is not None)
    print("  winners: " + ", ".join(f"{k} {v}" for k, v in c.most_common()))
    ca = Counter(g["agents"][g["result"]["winner"]] for g in games if won_round(g) is not None)
    if len(set(a for g in games for a in g["agents"])) > 2:
        print("  winners by agent: " + ", ".join(f"{k} {v}" for k, v in ca.most_common()))
    by_nat = defaultdict(list)
    for g in games:
        w = won_round(g)
        if w is not None:
            by_nat[names[g["result"]["winner"]]].append(w)
    print("  winning round by nation (median): " + ", ".join(
        f"{k} {sorted(v)[len(v) // 2]}" for k, v in sorted(by_nat.items(), key=lambda kv: -len(kv[1]))))
    row = []
    for r in (10, 20, 30, 40, 45, 50, 60, 70, 80, 90, 100):
        xs = [g["vp"][r] for g in games if r in g["vp"]]
        if xs:
            m, se = mean_se(xs)
            row.append(f"{r}: {m:.2f}±{se:.2f} (n={len(xs)})")
    print("  leader VP at round end (games running): " + "; ".join(row))


def pm(m, se, pct=False, nd=3):
    if pct:
        return f"{m:.0%}±{se:.0%}"
    s = f"{m:.{nd}f}±{se:.{nd}f}"
    return s.replace("0.", ".") if nd == 3 else s


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    md = "--md" in sys.argv
    longg = "--long" in sys.argv
    rows = [summarize(d) for d in args]
    if md:
        print("| run | games | TL | rounds | VP@10 | VP@20 | VP@30 | " + " | ".join(SHORT[k] for k in NAT) + " |")
        print("|---" * (7 + len(NAT)) + "|")
        for o in rows:
            print(f"| {o['run']} | {o['games']} | {pm(*o['tl'], pct=True)} | {pm(*o['rounds'], nd=1)} | "
                  f"{o['vp10'][0]:.2f} | {o['vp20'][0]:.2f} | {pm(*o['vp30'], nd=2)} | "
                  + " | ".join(pm(*o["place"][k]) if k in o["place"] else "-" for k in NAT) + " |")
        print()
        print("Outright win rate (sudden death or conquest) / first place (any end):")
        print()
        print("| run | " + " | ".join(SHORT[k] for k in NAT) + " |")
        print("|---" * (1 + len(NAT)) + "|")
        for o in rows:
            print(f"| {o['run']} | " + " | ".join(
                f"{pm(*o['win'][k], pct=True)} / {pm(*o['first'][k], pct=True)}" for k in NAT) + " |")
        print()
        for o in rows:
            if len(o["agents"]) > 1:
                print(f"{o['run']} agents: " + ", ".join(f"{k} {pm(*v)}" for k, v in o["agents"].items()))
    else:
        for o in rows:
            print(f"{o['run']}: {o['games']} games, TL {pm(*o['tl'], pct=True)}, rounds {pm(*o['rounds'], nd=1)}, "
                  f"VP@10 {o['vp10'][0]:.2f}, VP@20 {o['vp20'][0]:.2f}, VP@30 {pm(*o['vp30'], nd=2)}")
            for k in NAT:
                print(f"  {k:9} place {pm(*o['place'][k])}  win {pm(*o['win'][k], pct=True)}  "
                      f"first {pm(*o['first'][k], pct=True)}")
            if len(o["agents"]) > 1:
                print("  agents: " + ", ".join(f"{k} {pm(*v)}" for k, v in o["agents"].items()))
    if longg:
        for o in rows:
            print(f"{o['run']} (long):")
            long_report(o)


if __name__ == "__main__":
    main()
