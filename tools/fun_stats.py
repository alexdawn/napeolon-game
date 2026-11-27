#!/usr/bin/env python3
"""How fun are the games? Lead changes, comebacks, snowballs, closeness, length, feuds.

Usage: tools/fun_stats.py [--by-agent] RUN [RUN ...]

Each RUN is a tournament directory (its logs/ folder is read) or a single log file. Logs may be
plain or gzipped. One summary row per RUN (mean ± standard error over games):

- rounds: game length; tl: share of games that hit the turn limit.
- lead: lead changes per game, where the leader is the player with the largest territory share
  at the end of each round (ties keep the previous leader). lead_p: the same by P(win), only for
  logs with `attitudes` blocks.
- comeback: share of decisive games won by a player outside the top 2 at the halfway round.
- snowball: share of decisive games won by the leader at the end of round 5 (games of 5+ rounds),
  and snow3: by the leader a third of the way through.
- close: 1 - (top share - second share) of territories three quarters of the way through.
- feud / ally: share of (unordered pair, round) snapshots where both players' attitudes toward
  each other are below -0.15 / above 0.15 (attitude logs only); feuds/allies: pairs per game
  with such a spell lasting 3+ rounds.

--by-agent adds, per agent label: games, win rate, and snowball rate when that agent led at
round 5 (how often its lead was converted).
"""
import glob
import json
import math
import os
import sys
from collections import defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from logio import open_log  # noqa: E402

FEUD, ALLY = -0.15, 0.15
SNOW_ROUND = 5


def log_files(run):
    if os.path.isfile(run):
        return [run]
    d = os.path.join(run, "logs") if os.path.isdir(os.path.join(run, "logs")) else run
    return sorted(glob.glob(os.path.join(d, "*.jsonl")) + glob.glob(os.path.join(d, "*.jsonl.gz")))


def leader(shares, prev):
    m = max(shares)
    tops = [i for i, x in enumerate(shares) if x == m]
    return prev if prev in tops else tops[0]


def changes(seq):
    c, prev = 0, None
    for x in seq:
        if prev is not None and x != prev:
            c += 1
        prev = x
    return c


def spells(flags, k=3):
    run = best = 0
    for f in flags:
        run = run + 1 if f else 0
        best = max(best, run)
    return best >= k


def game_stats(path):
    header, result, by_round = None, None, {}
    with open_log(path) as f:
        for line in f:
            if '"turn_end"' not in line and '"header"' not in line and '"result"' not in line:
                continue
            v = json.loads(line)
            t = v.get("type")
            if t == "header":
                header = v
            elif t == "turn_end":
                by_round[v["round"]] = v  # last turn_end of each round
            elif t == "result":
                result = v
    if not header or not result or not by_round:
        return None
    # Scenario minor powers (`minor: true`, always the last seats) are not a side: left out.
    names = [p["name"].rsplit("#", 1)[0] for p in header["players"] if not p.get("minor")]
    n = len(names)
    rounds = sorted(by_round)
    snaps = [by_round[r] for r in rounds]
    shares = []
    for s in snaps:
        terr = s["territories"][:n]
        tot = sum(terr) or 1
        shares.append([x / tot for x in terr])
    leaders, prev = [], None
    for sh in shares:
        prev = leader(sh, prev)
        leaders.append(prev)
    g = {
        "names": names,
        "rounds": result["rounds"],
        "tl": result["reason"] == "turn_limit",
        "winner": result.get("winner"),
        "lead": changes(leaders),
    }
    k = len(snaps)
    half = shares[max(0, k // 2 - 1)]
    top2 = sorted(range(n), key=lambda i: -half[i])[:2]
    g["comeback"] = None if g["winner"] is None else g["winner"] not in top2
    third = leaders[max(0, k // 3 - 1)]
    g["snow3"] = None if g["winner"] is None else g["winner"] == third
    g["leader5"] = leaders[SNOW_ROUND - 1] if k >= SNOW_ROUND else None
    g["snow"] = None if g["winner"] is None or g["leader5"] is None else g["winner"] == g["leader5"]
    q = sorted(shares[max(0, (3 * k) // 4 - 1)], reverse=True)
    g["close"] = 1 - (q[0] - (q[1] if n > 1 else 0))
    if all("attitudes" in s for s in snaps):
        ps, prev = [], None
        for s in snaps:
            prev = leader(s["attitudes"]["p_win"][:n], prev)
            ps.append(prev)
        g["lead_p"] = changes(ps)
        feud_snaps = ally_snaps = pairs_seen = 0
        feuds = allies = 0
        for i in range(n):
            for j in range(i + 1, n):
                ff, aa = [], []
                for s in snaps:
                    if not (s["alive"][i] and s["alive"][j]):
                        continue
                    b = s["attitudes"]["beta"]
                    f_ = b[i][j] < FEUD and b[j][i] < FEUD
                    a_ = b[i][j] > ALLY and b[j][i] > ALLY
                    ff.append(f_)
                    aa.append(a_)
                    feud_snaps += f_
                    ally_snaps += a_
                    pairs_seen += 1
                feuds += spells(ff)
                allies += spells(aa)
        g["feud"] = feud_snaps / max(pairs_seen, 1)
        g["ally"] = ally_snaps / max(pairs_seen, 1)
        g["feuds"] = feuds
        g["allies"] = allies
    return g


def mse(xs):
    xs = [float(x) for x in xs if x is not None]
    n = len(xs)
    if n == 0:
        return float("nan"), float("nan"), 0
    m = sum(xs) / n
    v = sum((x - m) ** 2 for x in xs) / max(n - 1, 1)
    return m, math.sqrt(v / n), n


COLS = ["rounds", "tl", "lead", "lead_p", "comeback", "snow", "snow3", "close", "feud", "ally", "feuds", "allies"]


def summarise(label, games):
    out = [f"{label}: {len(games)} games"]
    cells = []
    for c in COLS:
        m, se, n = mse(g.get(c) for g in games)
        if n:
            cells.append(f"{c} {m:.3f}±{se:.3f}" if c != "rounds" else f"{c} {m:.1f}±{se:.1f}")
    out.append("  " + "  ".join(cells))
    return "\n".join(out)


def by_agent(games):
    acc = defaultdict(lambda: {"games": 0, "wins": 0, "led": 0, "converted": 0})
    for g in games:
        for i, a in enumerate(g["names"]):
            r = acc[a]
            r["games"] += 1
            r["wins"] += g["winner"] == i
            if g.get("leader5") == i and g["winner"] is not None:
                r["led"] += 1
                r["converted"] += g["winner"] == i
    lines = []
    for a, r in sorted(acc.items()):
        conv = r["converted"] / r["led"] if r["led"] else float("nan")
        lines.append(f"    {a[:72]:72s} games {r['games']:5d}  win {r['wins'] / r['games']:.3f}  led@5 {r['led']:4d}  converted {conv:.3f}")
    return "\n".join(lines)


def main(argv):
    agent = "--by-agent" in argv
    argv = [a for a in argv if a != "--by-agent"]
    if not argv:
        print(__doc__)
        return 1
    for run in argv:
        games = [g for g in (game_stats(p) for p in log_files(run)) if g]
        print(summarise(run, games))
        if agent:
            print(by_agent(games))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
