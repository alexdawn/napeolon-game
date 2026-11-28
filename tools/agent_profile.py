"""Per-agent play profile from game logs: attacks per turn and their odds, armies lost per
territory taken, placement spread, fortifies, regions held, and territory/army share by round.

Usage: python3 tools/agent_profile.py LOG... (plain or gzipped JSONL)
"""
import json
import sys
from collections import defaultdict

from logio import open_log


def main(paths):
    agg = defaultdict(lambda: defaultdict(float))
    share = defaultdict(lambda: defaultdict(list))  # agent -> round -> [terr share]
    for path in paths:
        with open_log(path) as f:
            header = json.loads(f.readline())
            agents = [p["agent"].split(":")[0] for p in header["players"]]
            mp = json.load(open(header["map_file"]))
            region = [t["region"] for t in mp["territories"]]
            members = defaultdict(set)
            for t in mp["territories"]:
                members[t["region"]].add(t["id"])
            owner = None
            first_elim = None
            for line in f:
                d = json.loads(line)
                ty = d.get("type")
                if ty == "setup":
                    owner = list(d["owner"])
                elif ty == "action":
                    p = d.get("player")
                    a = agents[p]
                    act = d["action"]
                    k = act["kind"]
                    st = agg[a]
                    if k in ("blitz", "attack"):
                        st["attacks"] += 1
                    if k == "place":
                        st["places"] += 1
                    if k == "fortify":
                        st["fortifies"] += 1
                    if k == "end_turn" or k == "fortify":
                        pass
                    for e in d.get("events", []):
                        ek = e.get("kind")
                        if ek == "battle":
                            st["lost_att"] += e.get("attacker_losses", 0)
                            st["killed"] += e.get("defender_losses", 0)
                            dp = owner[e["to"]] if owner is not None else None
                            if dp is not None and dp != p:
                                agg[agents[dp]]["lost_def"] += e.get("defender_losses", 0)
                                agg[agents[dp]]["killed_def"] += e.get("attacker_losses", 0)
                                agg[agents[dp]]["defences"] += 1
                        if ek in ("moved", "landed") and owner is not None and (ek == "moved" or e.get("conquered")):
                            if owner[e["to"]] != e["player"]:
                                st["conquests"] += 1
                            owner[e["to"]] = e["player"]
                        if ek == "eliminated" and first_elim is None:
                            first_elim = e["player"]
                            agg[agents[e["player"]]]["first_out"] += 1
                elif ty == "turn_end":
                    p = d["player"]
                    a = agents[p]
                    agg[a]["turns"] += 1
                    r = d["round"]
                    tot = sum(d["territories"])
                    share[a][r].append(d["territories"][p] / tot)
                    agg[a]["armies_sum"] += d["armies"][p]
                    agg[a]["income_sum"] += d["income"][p]
                elif ty == "result":
                    pl = d["placements"]
                    for i, s in enumerate(pl):
                        agg[agents[s]]["place_" + str(i)] += 1
    for a, st in agg.items():
        t = max(st["turns"], 1)
        print(f"{a}: turns {int(t)}; attacks/turn {st['attacks']/t:.2f}; conquests/turn {st['conquests']/t:.2f}; "
              f"att lost/killed {st['lost_att']/max(st['killed'],1):.2f}; def lost/killed {st['lost_def']/max(st['killed_def'],1):.2f}; "
              f"places/turn {st['places']/t:.2f}; fortify/turn {st['fortifies']/t:.2f}; mean armies {st['armies_sum']/t:.1f}; "
              f"income {st['income_sum']/t:.1f}; first out {int(st['first_out'])}; "
              + " ".join(f"p{i}:{int(st['place_'+str(i)])}" for i in range(6) if st['place_'+str(i)]))
    rounds = [1, 3, 5, 8, 12, 16, 20, 30]
    print("territory share by round: " + " ".join(f"r{r}" for r in rounds))
    for a, rs in share.items():
        print(f"  {a}: " + " ".join(f"{sum(rs[r])/len(rs[r]):.2f}" if rs.get(r) else "-" for r in rounds))


if __name__ == "__main__":
    main(sys.argv[1:])
