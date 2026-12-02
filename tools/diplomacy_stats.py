#!/usr/bin/env python3
"""Diplomacy round statistics over Europe logs (docs/notes.md, "Europe 1805: diplomacy round").

Per game: offers made and accepted by deal, treaties broken by nation, subsidies paid by
payer, unrest (passivity rises, appeasement paid, revolts) by nation, marches through access.

Usage: tools/diplomacy_stats.py LOGDIR [--out FILE]
"""
import argparse
import glob
import json
import os
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from logio import open_log  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("logdir")
    ap.add_argument("--out")
    a = ap.parse_args()
    files = sorted(glob.glob(os.path.join(a.logdir, "*.jsonl*")))
    games = 0
    made, accepted, paid_offer = Counter(), Counter(), Counter()
    by_pair = Counter()
    broken, broken_with = Counter(), Counter()
    subsidy = Counter()
    passive, appeased, revolts, unrest_rise = Counter(), Counter(), Counter(), Counter()
    through = Counter()
    trade_rounds = Counter()
    names = []
    for f in files:
        with open_log(f) as fh:
            for line in fh:
                d = json.loads(line)
                t = d.get("type")
                if t == "setup":
                    names = [n["name"] for n in d.get("nations", [])]
                    games += 1
                elif t == "action":
                    act = d["action"]
                    if act["kind"] == "march_through":
                        through[d["player"]] += 1
                    for e in d.get("events", []):
                        k = e["kind"]
                        if k == "offer_made":
                            made[e["deal"]] += 1
                        elif k == "offer_answered" and e["accepted"]:
                            accepted[e["deal"]] += 1
                            paid_offer[e["from"]] += e.get("payment", 0)
                            by_pair[(e["from"], e["player"], e["deal"])] += 1
                            if e["deal"] == "trade":
                                trade_rounds[e["from"]] += 1
                                trade_rounds[e["player"]] += 1
                        elif k == "treaty_broken":
                            broken[e["player"]] += 1
                            broken_with[e["with"]] += 1
                        elif k == "subsidy":
                            subsidy[(e["player"], e["to"])] += e["amount"]
                        elif k == "unrest":
                            unrest_rise[e["player"]] += e["rise"]
                            if e.get("passive"):
                                passive[e["player"]] += 1
                        elif k == "appeased":
                            appeased[e["player"]] += e["amount"]
                        elif k == "revolt":
                            revolts[e["player"]] += 1
    g = max(games, 1)
    nm = lambda p: names[p] if p < len(names) else str(p)  # noqa: E731
    out = [f"games: {games}"]
    out.append("offers per game (made / accepted): " + ", ".join(
        f"{deal} {made[deal] / g:.2f}/{accepted[deal] / g:.2f}" for deal in ["peace", "access", "trade"]))
    out.append("payments with accepted offers per game: " + ", ".join(f"{nm(p)} {v / g:.2f}" for p, v in paid_offer.most_common()))
    out.append("accepted deals per game (proposer -> responder: deal): " + ", ".join(
        f"{nm(a)}->{nm(b)} {deal} {v / g:.2f}" for (a, b, deal), v in by_pair.most_common(12)))
    out.append(f"treaties broken per game: {sum(broken.values()) / g:.3f}; by breaker: " + ", ".join(
        f"{nm(p)} {v / g:.3f}" for p, v in broken.most_common()) + "; victims: " + ", ".join(
        f"{nm(p)} {v / g:.3f}" for p, v in broken_with.most_common()))
    payers = defaultdict(int)
    for (p, _), v in subsidy.items():
        payers[p] += v
    out.append("subsidies paid per game by payer: " + ", ".join(f"{nm(p)} {v / g:.1f}" for p, v in sorted(payers.items(), key=lambda x: -x[1])))
    out.append("subsidies per game (payer -> recipient): " + ", ".join(
        f"{nm(a)}->{nm(b)} {v / g:.1f}" for (a, b), v in subsidy.most_common(10)))
    out.append("unrest rise per game: " + ", ".join(f"{nm(p)} {v / g:.1f}" for p, v in unrest_rise.most_common()))
    out.append("passive rises per game: " + ", ".join(f"{nm(p)} {v / g:.2f}" for p, v in passive.most_common()))
    out.append("appeasement paid per game: " + ", ".join(f"{nm(p)} {v / g:.1f}" for p, v in appeased.most_common()))
    out.append("revolts per game: " + ", ".join(f"{nm(p)} {v / g:.3f}" for p, v in revolts.most_common()))
    out.append("marches through access per game: " + ", ".join(f"{nm(p)} {v / g:.2f}" for p, v in through.most_common()))
    text = "\n".join(out)
    print(text)
    if a.out:
        open(a.out, "w").write(text + "\n")


if __name__ == "__main__":
    main()
