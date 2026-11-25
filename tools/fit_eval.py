#!/usr/bin/env python3
"""Fit a win-probability evaluation to logged positions (output of `arena features`).

Model: conditional logit over the living players of one snapshot,
    P(p wins) = exp(w . f_p) / sum_q exp(w . f_q),
which is exactly what MCTS's `eval=learned` computes. Features that are equal for every
player in a snapshot cancel out, so only differences between players matter.

Each game gets total weight 1, spread over its snapshots, so long games don't dominate.
Accuracy is always measured on held-out games: a random 20% of games, and leave-one-map-out.

Turn-limit games are draws among the survivors by default (`target` column; `--target won`
uses the adjudicated winner instead).

Usage:
    tools/.venv/bin/python tools/fit_eval.py runs/features [--out weights.json]
        [--features a,b,c] [--drop-turn-limit] [--target soft|won] [--l2 1e-3] [--ablate]
"""
import argparse
import csv
import json
import sys

import numpy as np


def load(d):
    with open(f"{d}/rows.csv") as f:
        header = f.readline().strip().split(",")
    data = np.loadtxt(f"{d}/rows.csv", delimiter=",", skiprows=1, dtype=np.float64)
    cols = {n: i for i, n in enumerate(header)}
    games = {}
    with open(f"{d}/games.csv") as f:
        for r in csv.DictReader(f):
            games[int(r["game"])] = r
    return header, cols, data, games


class Data:
    """Rows sorted into contiguous snapshot groups."""

    def __init__(self, X, won, gid, turn, weight, extra):
        self.X, self.won, self.gid, self.turn, self.w_row = X, won, gid, turn, weight
        self.extra = extra
        key = gid * 100000 + turn
        starts = np.flatnonzero(np.r_[True, key[1:] != key[:-1]])
        self.starts = starts
        self.group = np.repeat(np.arange(len(starts)), np.diff(np.r_[starts, len(key)]))
        self.ng = len(starts)
        # Snapshot weight: from its first row.
        self.wg = weight[starts]
        # `won` is the training target per row: 0/1, or a soft share (a turn-limit draw).
        self.y = won
        self.has_winner = np.add.reduceat(won, starts) > 0.5

    def subset(self, mask_rows):
        idx = np.flatnonzero(mask_rows)
        return Data(self.X[idx], self.won[idx], self.gid[idx], self.turn[idx], self.w_row[idx],
                    {k: v[idx] for k, v in self.extra.items()})


def group_softmax(d, u):
    m = np.maximum.reduceat(u, d.starts)
    e = np.exp(u - m[d.group])
    z = np.add.reduceat(e, d.starts)
    return e / z[d.group]


def nll(d, p):
    """Mean weighted cross-entropy of the targets (the winner's -log p for 0/1 targets), and the
    target mass on the top pick (accuracy for 0/1 targets)."""
    ok = d.has_winner
    w = d.wg[ok]
    ce = -np.add.reduceat(d.y * np.log(np.maximum(p, 1e-12)), d.starts)[ok]
    loss = (w * ce).sum() / w.sum()
    mx = np.maximum.reduceat(p, d.starts)
    top = (p >= mx[d.group] - 1e-12).astype(float)
    credit = np.add.reduceat(d.y * top, d.starts) / np.add.reduceat(top, d.starts)
    acc = (w * credit[ok]).sum() / w.sum()
    return loss, acc


def fit(d, l2=1e-3, iters=50):
    """Newton's method on the weighted conditional-logit likelihood with an L2 penalty."""
    k = d.X.shape[1]
    w = np.zeros(k)
    ok = d.has_winner
    gw = np.where(ok, d.wg, 0.0)
    W = gw.sum()
    rw = gw[d.group]
    xwin = ((gw[d.group] * d.y)[:, None] * d.X).sum(0)
    for _ in range(iters):
        p = group_softmax(d, d.X @ w)
        xbar = np.add.reduceat(d.X * p[:, None], d.starts)  # (ng, k)
        grad = (xwin - (gw[:, None] * xbar).sum(0)) / W - l2 * w
        H = ((d.X * (p * rw)[:, None]).T @ d.X - (xbar * gw[:, None]).T @ xbar) / W + l2 * np.eye(k)
        step = np.linalg.solve(H, grad)
        w += step
        if np.abs(step).max() < 1e-8:
            break
    return w


def baseline_probs(d, cols_in_X, kind):
    """The current MCTS evaluations, normalised over living players: shares, or shares+regions."""
    f = lambda n: d.extra[n]
    v = (f("territory_share") + f("army_share") + f("income_share"))
    if kind == "regions":
        v = (v + f("region_score")) / 4
    else:
        v = v / 3
    z = np.add.reduceat(v, d.starts)
    return v / z[d.group]


def td_targets(d, w, lam):
    """TD(lambda) targets per row: G_t = (1 - lam) * V_{t+1} + lam * G_{t+1} over a game's
    snapshots, ending at the game's outcome (the row targets, which are constant per game and
    seat). V is the model's win probability with weights `w`. Rows of a snapshot that are gone
    by the next snapshot get only the lam * G share, so each snapshot's targets still sum to 1."""
    seat = d.extra["seat"].astype(int)
    S = seat.max() + 1
    V = np.zeros((d.ng, S))
    Z = np.zeros((d.ng, S))
    p = group_softmax(d, d.X @ w)
    V[d.group, seat] = p
    Z[d.group, seat] = d.extra["outcome"]
    ggame = d.gid[d.starts]
    nxt = np.r_[np.arange(1, d.ng), -1]
    last = np.r_[ggame[1:] != ggame[:-1], True]
    nxt[last] = -1
    # Distance from each snapshot to its game's last snapshot.
    depth = np.zeros(d.ng, dtype=int)
    for g in range(d.ng - 2, -1, -1):
        if not last[g]:
            depth[g] = depth[g + 1] + 1
    G = np.zeros((d.ng, S))
    G[last] = Z[last]
    for k in range(1, depth.max() + 1):
        idx = np.flatnonzero(depth == k)
        n = nxt[idx]
        G[idx] = (1 - lam) * V[n] + lam * G[n]
    # Keep only seats present in each snapshot, renormalised (players can't come back).
    present = np.zeros((d.ng, S), bool)
    present[d.group, seat] = True
    G = np.where(present, G, 0.0)
    G /= np.maximum(G.sum(1, keepdims=True), 1e-12)
    return G[d.group, seat]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("--features", help="comma-separated subset (default: all)")
    ap.add_argument("--l2", type=float, default=1e-3)
    ap.add_argument("--drop-turn-limit", action="store_true")
    ap.add_argument("--target", default="soft", choices=["soft", "won"],
                    help="soft: turn-limit games are draws among survivors (default); won: adjudicated winner")
    ap.add_argument("--ablate", action="store_true", help="drop-one-feature and single-feature fits")
    ap.add_argument("--card-bonus", help="only games with this card rule (fixed | escalating)")
    ap.add_argument("--maps", help="only games on these maps (comma-separated ids)")
    ap.add_argument("--td-lambda", type=float, help="fit TD(lambda) targets (fitted value iteration)")
    ap.add_argument("--td-iters", type=int, default=3, help="TD refit rounds")
    ap.add_argument("--out", help="write weights as JSON")
    a = ap.parse_args()

    header, cols, data, games = load(a.dir)
    all_feats = header[header.index("seat") + 1 : header.index("placement")]
    feats = a.features.split(",") if a.features else all_feats
    gid = data[:, cols["game"]].astype(np.int64)
    keep = np.ones(len(data), bool)
    if a.drop_turn_limit:
        tl = np.array([games[g]["reason"] == "turn_limit" for g in range(max(games) + 1)])
        keep &= ~tl[gid]
    if a.card_bonus:
        cb = np.array([games[g]["card_bonus"] == a.card_bonus for g in range(max(games) + 1)])
        keep &= cb[gid]
    if a.maps:
        mm = np.array([games[g]["map"] in a.maps.split(",") for g in range(max(games) + 1)])
        keep &= mm[gid]
    data, gid = data[keep], gid[keep]
    turn = data[:, cols["turn"]].astype(np.int64)
    # Game weight 1, spread over its snapshots.
    key = gid * 100000 + turn
    snap_start = np.r_[True, key[1:] != key[:-1]]
    snaps_per_game = np.bincount(gid[snap_start], minlength=gid.max() + 1)
    weight = 1.0 / snaps_per_game[gid]
    X = data[:, [cols[n] for n in feats]]
    maps = np.array([games[g]["map"] for g in gid])
    turns_total = np.array([int(games[g]["turns"]) for g in range(max(games) + 1)])
    extra = {n: data[:, cols[n]] for n in ["territory_share", "army_share", "income_share", "region_score"]}
    extra["map"] = maps
    extra["seat"] = data[:, cols["seat"]]
    extra["progress"] = turn / np.maximum(turns_total[gid], 1)
    label = "won" if a.target == "won" or "target" not in cols else "target"
    extra["outcome"] = data[:, cols[label]]
    D = Data(X, data[:, cols[label]], gid, turn, weight, extra)
    print(f"training target: {label}")
    n_games = len(np.unique(gid))
    print(f"{n_games} games, {D.ng} snapshots, {len(X)} rows, {len(feats)} features")

    rng = np.random.default_rng(0)
    ug = np.unique(gid)
    test_games = set(rng.choice(ug, size=len(ug) // 5, replace=False).tolist())
    is_test = np.array([g in test_games for g in gid])
    train, test = D.subset(~is_test), D.subset(is_test)

    def report(name, d, p):
        loss, acc = nll(d, p)
        print(f"  {name:28s} loss {loss:.4f}  acc {acc:.3f}")
        return loss

    w = fit(train, a.l2)
    if a.td_lambda is not None:
        # Fitted TD(lambda): targets from the current model's later predictions, refit, repeat.
        # Evaluation below is still against final outcomes (test.y is untouched).
        for it in range(a.td_iters):
            train.y = td_targets(train, w, a.td_lambda)
            train.has_winner = np.add.reduceat(train.y, train.starts) > 0.5
            w_new = fit(train, a.l2)
            print(f"  TD(lambda={a.td_lambda}) round {it + 1}: max weight change {np.abs(w_new - w).max():.4f}")
            w = w_new
    print("\nHeld-out games (20%): mean log loss of the winner, accuracy of the top pick")
    alive = np.add.reduceat(np.ones(test.X.shape[0]), test.starts)[test.group]
    print(f"  {'uniform':28s} loss {nll(test, 1.0 / alive)[0]:.4f}")
    report("eval=shares (current)", test, baseline_probs(test, None, "shares"))
    report("eval=regions", test, baseline_probs(test, None, "regions"))
    p_test = group_softmax(test, test.X @ w)
    report("learned", test, p_test)

    print("\nBy game progress (turn / game length), held-out games:")
    for lo, hi in [(0, .25), (.25, .5), (.5, .75), (.75, 1.01)]:
        m = (test.extra["progress"] >= lo) & (test.extra["progress"] < hi)
        sub = test.subset(m)
        if sub.ng == 0:
            continue
        ps = baseline_probs(sub, None, "shares")
        pl = group_softmax(sub, sub.X @ w)
        ls, as_ = nll(sub, ps)
        ll, al = nll(sub, pl)
        alive = np.add.reduceat(np.ones(sub.X.shape[0]), sub.starts)[sub.group]
        lu, _ = nll(sub, 1.0 / alive)
        print(f"  {lo:.2f}-{hi:.2f}: uniform {lu:.4f} | shares {ls:.4f} acc {as_:.3f} | learned {ll:.4f} acc {al:.3f}")

    print("\nLeave-one-map-out (fit on the other maps):")
    for m in sorted(set(maps.tolist())) if len(set(maps.tolist())) > 1 else []:
        tr, te = D.subset(maps != m), D.subset(maps == m)
        wm = fit(tr, a.l2)
        ls, _ = nll(te, baseline_probs(te, None, "shares"))
        ll, al = nll(te, group_softmax(te, te.X @ wm))
        print(f"  {m:24s} games {len(np.unique(te.gid)):5d}  shares {ls:.4f}  learned {ll:.4f}  acc {al:.3f}")

    # Final fit on everything.
    w_all = fit(D, a.l2)
    if a.td_lambda is not None:
        for _ in range(a.td_iters):
            D.y = td_targets(D, w_all, a.td_lambda)
            D.has_winner = np.add.reduceat(D.y, D.starts) > 0.5
            w_all = fit(D, a.l2)
    sd = np.sqrt(np.cov(X.T, aweights=weight).diagonal()) if X.shape[1] > 1 else X.std(0, keepdims=True)
    print("\nWeights (all games). 'x sd' = weight times the feature's standard deviation:")
    for n, wi, s in sorted(zip(feats, w_all, sd), key=lambda t: -abs(t[1] * t[2])):
        print(f"  {n:22s} {wi:9.3f}   x sd {wi * s:7.3f}")

    if a.ablate:
        base, _ = nll(test, p_test)
        print("\nDrop one feature (held-out loss increase; bigger = more useful beyond the rest):")
        res = []
        for i, n in enumerate(feats):
            keep_i = [j for j in range(len(feats)) if j != i]
            tr = Data(train.X[:, keep_i], train.won, train.gid, train.turn, train.w_row, train.extra)
            te = Data(test.X[:, keep_i], test.won, test.gid, test.turn, test.w_row, test.extra)
            wi = fit(tr, a.l2)
            li, _ = nll(te, group_softmax(te, te.X @ wi))
            res.append((li - base, n))
        for dl, n in sorted(res, reverse=True):
            print(f"  {n:22s} {dl:+.4f}")
        print("\nSingle feature alone (held-out loss):")
        res = []
        for i, n in enumerate(feats):
            tr = Data(train.X[:, [i]], train.won, train.gid, train.turn, train.w_row, train.extra)
            te = Data(test.X[:, [i]], test.won, test.gid, test.turn, test.w_row, test.extra)
            wi = fit(tr, a.l2)
            li, _ = nll(te, group_softmax(te, te.X @ wi))
            res.append((li, n, wi[0]))
        for li, n, wi in sorted(res):
            print(f"  {n:22s} {li:.4f}  (w {wi:+.2f})")

    if a.out:
        with open(a.out, "w") as f:
            json.dump({"features": dict(zip(feats, [round(float(x), 5) for x in w_all])),
                       "games": int(n_games), "source": a.dir}, f, indent=2)
        print(f"\nwrote {a.out}")


if __name__ == "__main__":
    main()
