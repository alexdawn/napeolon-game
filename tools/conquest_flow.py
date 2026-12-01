#!/usr/bin/env python3
"""Who takes territory from whom in Europe 1805 logs (balance round, docs/notes.md).

Prints, per game, territories conquered from each major (rows: taker, columns: loser), the
round each major is eliminated (mean, share of games), and the victory cities each nation holds
at the end (per game). Usage: tools/conquest_flow.py LOGDIR [--out FILE]
"""
import argparse, glob, json, os, sys, collections
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from logio import open_log

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("logdir")
    ap.add_argument("--out")
    a = ap.parse_args()
    paths = sorted(glob.glob(os.path.join(a.logdir, "*.jsonl*")))
    flow = collections.Counter()
    elim = collections.defaultdict(list)
    vpend = collections.Counter()
    names = None; majors = 7; n = 0; cityname = {}
    early = collections.Counter()  # conquests in rounds 1-5
    for p in paths:
        owner = None; rnd = 0
        with open_log(p) as f:
            for line in f:
                e = json.loads(line)
                t = e.get("type")
                if t == "setup":
                    names = [x["name"] for x in e["nations"]] if "nations" in e else names
                    owner = list(e.get("owner") or [])
                    vc = e.get("victory_cities") or []
                    cityname = {c["territory"]: c.get("city", str(c["territory"])) for c in vc} if vc and isinstance(vc[0], dict) else {c: str(c) for c in vc}
                elif t == "action":
                    rnd = e.get("round", rnd)
                    for ev in e.get("events", []):
                        k = ev.get("kind")
                        if k == "conquered" or (k in ("landed", "landing_ended") and ev.get("conquered") and "previous_owner" in ev):
                            q, v = ev["player"], ev["previous_owner"]
                            flow[(q, v)] += 1
                            if rnd <= 5: early[(q, v)] += 1
                            if owner is not None: owner[ev["to"]] = q
                        elif k == "liberated" and owner is not None:
                            owner[ev["territory"]] = ev["player"]
                        elif k in ("revolt",) and owner is not None:
                            owner[ev["territory"]] = ev["rebels"]
                        elif k == "uprising" and ev.get("taken") and owner is not None:
                            owner[ev["territory"]] = ev["rebels"]
                        elif k == "eliminated" and ev["player"] < majors:
                            elim[ev["player"]].append(rnd)
        n += 1
        if owner:
            for tt, c in cityname.items():
                if owner[tt] < majors: vpend[(owner[tt], c)] += 1
    names = names or [str(i) for i in range(20)]
    nm = lambda i: names[i][:8] if i < len(names) else str(i)
    out = []
    out.append(f"games: {n}")
    out.append("territories taken per game (row takes from column; 'min' = minors/rebels):")
    out.append("taker    " + " ".join(f"{nm(v):>8}" for v in range(majors)) + "      min")
    for q in range(majors):
        row = [flow[(q, v)] / n for v in range(majors)]
        mn = sum(c for (qq, v), c in flow.items() if qq == q and v >= majors) / n
        out.append(f"{nm(q):8} " + " ".join(f"{x:8.2f}" for x in row) + f" {mn:8.2f}")
    out.append("taken in rounds 1-5 per game (same layout):")
    for q in range(majors):
        row = [early[(q, v)] / n for v in range(majors)]
        out.append(f"{nm(q):8} " + " ".join(f"{x:8.2f}" for x in row))
    out.append("eliminated (share of games, mean round):")
    for v in range(majors):
        r = elim[v]
        out.append(f"  {nm(v):8} {len(r)/n:5.0%}  round {sum(r)/len(r) if r else 0:5.1f}")
    out.append("victory cities held at the end (share of games):")
    for q in range(majors):
        cs = sorted(((c, k) for (qq, k), c in vpend.items() if qq == q), reverse=True)
        out.append(f"  {nm(q):8} " + ", ".join(f"{k} {c/n:.2f}" for c, k in cs))
    s = "\n".join(out)
    if a.out:
        open(a.out, "w").write(s + "\n")
    print(s)

main()
