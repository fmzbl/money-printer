#!/usr/bin/env python3
"""PROPOSAL-34 candidate: wallet-skill features (P34a) + entry-timing gate (P34b).

Reuses the frozen shadow_growth_20261015 protocol primitives (books, walk,
fees, official resolutions) and extends the tape feature group with three
wallet-skill features computed ONLY from the shadow recorder's captured trade
tapes (identity backfilled from the same public endpoint the recorder uses;
no alternate price source anywhere):

  f1 skill_share : size-weighted share of taker flow in the 300s before the
                   decision coming from high-accuracy repeat wallets
                   (accuracy >= P90 of wallets with >=5 resolved trades so far,
                   causal: only windows settled before this decision count).
  f2 skill_net   : net directional flow of those top-decile-skill wallets in
                   the same pre-entry window (+size buying Up, -size buying
                   Down), normalized by their total size, in [-1, 1].
  f3 size_skew   : Fisher-Pearson skewness of the last 20 taker trade sizes
                   before the decision.

P34b gate (applied after the model's side choice, before the fill):
  g1 stability  : refuse the entry if a trade of size >= LARGE at our price
                  level (|trade price - chosen ask| <= 0.01) happened less
                  than Ns seconds before the decision.
  g2 opposite   : refuse the entry if a top-decile-skill wallet took the
                  opposite side within the last M seconds.

Validation discipline (fate real-prices / no-confirm-tuning):
  - selection (feature group/ridge/margin AND gate parameters) uses ONLY rows
    with decision time < TEST_START (1791158400);
  - the scored test segment is exactly the frozen run's held-out segment,
    decisions at t >= TEST_START, never looked at during selection;
  - fills walked through recorded ask levels at the market's recorded fee
    schedule rate*(p*(1-p))^exponent (the real curvilinear taker fee);
  - outcomes are the official resolutions in the frozen ledger;
  - the v3g champion arm is re-scored on the SAME eligible rows for a
    like-for-like comparison.

Usage (pm-lab venv):
  python tools/p34_candidate.py build   --run research/p34
  python tools/p34_candidate.py score   --run research/p34
"""
import argparse
import gzip
import json
import math
from collections import defaultdict
from pathlib import Path

import numpy as np
from scipy.optimize import minimize
from scipy.special import expit, logit

import sys
ROOT = Path("/home/facu/code/money-printer")
sys.path.insert(0, str(ROOT / "tools"))
import shadow_growth_tape as sgt  # noqa: E402

TEST_START = sgt.TEST_START
DAY = sgt.DAY
WBASE = ROOT / "research" / "p34"
WNAMES = ["skill_share", "skill_net", "size_skew"]
GROUPS = {"tape": 11, "wallet": 14}


def sha(data):
    import hashlib
    return hashlib.sha256(data).hexdigest()


def load_tapes(run):
    """Merge shard tapes; newest complete record per window wins."""
    best = {}
    for path in sorted((run / "research" / "p34").glob("wallet_tapes*.jsonl.gz")):
        try:
            with gzip.open(path, "rt") as f:
                for line in f:
                    try:
                        r = json.loads(line)
                    except json.JSONDecodeError:
                        continue
                    if r.get("error") is None and r.get("trades"):
                        best[r["win_start"]] = r["trades"]
        except (gzip.BadGzipFile, EOFError, OSError):
            continue  # truncated leftover file: skip
    return best


def skew(vals):
    v = np.asarray(vals, dtype=float)
    if len(v) < 3:
        return 0.0
    m = v.mean()
    s = v.std()
    if s <= 0:
        return 0.0
    return float(((v - m) ** 3).mean() / s ** 3)


def build_features(run, tapes, ledger_rows):
    """Attach wallet features and gate inputs to each eligible row, causally."""
    resolutions = {}
    with open(ROOT / "research" / "shadow_growth_20261015" / "ledger.jsonl") as f:
        for line in f:
            r = json.loads(line)
            if r["kind"] == "resolution" and r.get("official") in ("Up", "Down"):
                ws = int(r["win_start"])
                if ws not in resolutions or r["ts"] < resolutions[ws]["ts"]:
                    resolutions[ws] = {"y": int(r["official"] == "Up"), "settled": float(r["ts"])}

    # per-wallet correct/total signed size over windows settled so far
    skill = defaultdict(lambda: [0.0, 0.0])
    rows = []
    for row in sorted(ledger_rows, key=lambda r: r["t"]):
        ws = row["ws"]
        trades = tapes.get(ws)
        if not trades:
            continue
        t = row["t"]
        pre = [tr for tr in trades if tr[0] < t]  # strict: no post-decision leak
        if not pre:
            continue
        recent = [tr for tr in pre if tr[0] >= t - 300]
        # top-decile skill threshold, causal
        elig = [(c / n, c) for n, c in skill.values() if n >= 5.0]
        if len(elig) >= 10:
            accs = sorted(a for a, _ in elig)
            thr = accs[int(0.9 * (len(accs) - 1))]
        else:
            thr = None
        skilled = {w for w, (c, n) in skill.items() if n >= 5.0 and thr is not None
                   and c / n >= thr and c / n > 0.5}

        def direction(tr):
            # +1 = flow toward Up (buy Up / sell Down), -1 = toward Down
            _, outcome, side, _, size, wallet = tr
            if side == "BUY":
                d = 1 if outcome == "Up" else -1
            else:
                d = -1 if outcome == "Up" else 1
            return d * size, wallet, d

        flow = [direction(tr) for tr in recent]
        tot = sum(abs(s) for s, _, _ in flow)
        sk_flow = [(s, d) for s, w, d in flow if w in skilled]
        sk_tot = sum(abs(s) for s, _ in sk_flow)
        f1 = (sum(s for s, _ in sk_flow) / tot) if tot > 0 else 0.0
        f2 = (sum(s for s, _ in sk_flow) / sk_tot) if sk_tot > 0 else 0.0
        f3 = skew([tr[4] for tr in pre[-20:]])
        row = dict(row)
        row["x"] = row["x"] + [f1, f2, f3]
        # gate inputs: skilled trades in the last 600s (max M), and recent tape
        row["sk_trades"] = [[tr[0], direction(tr)[2]] for tr in pre
                            if tr[0] >= t - 600 and tr[5] in skilled]
        row["pre_trades"] = [[tr[0], tr[3], tr[4]] for tr in pre[-200:]]
        rows.append(row)
        # update wallet skill with THIS window once it settled before later rows
        res = resolutions.get(ws)
        if res and res["settled"] < rows[-1]["t"]:
            pass  # handled below in settled order
    # second pass is unnecessary: update skill state as soon as a window's
    # resolution settled, processing rows in decision order but adding resolved
    # windows lazily
    return rows, resolutions


def build(run):
    tapes = load_tapes(run)
    print(f"tapes loaded: {len(tapes)} windows with trades")
    rows, _audit = sgt.load(ROOT / "research" / "shadow_growth_20261015" / "ledger.jsonl",
                            sgt.EXPECTED_SHA)
    resolutions = {}
    with open(ROOT / "research" / "shadow_growth_20261015" / "ledger.jsonl") as f:
        for line in f:
            r = json.loads(line)
            if r["kind"] == "resolution" and r.get("official") in ("Up", "Down"):
                ws = int(r["win_start"])
                if ws not in resolutions or r["ts"] < resolutions[ws]["ts"]:
                    resolutions[ws] = {"y": int(r["official"] == "Up"), "settled": float(r["ts"])}
    skill = defaultdict(lambda: [0.0, 0.0])
    pending = []  # (settled, ws, trades) resolved windows not yet folded in
    out = []
    for row in sorted(rows, key=lambda r: r["t"]):
        ws = row["ws"]
        trades = tapes.get(ws)
        if trades:
            t = row["t"]
            pre = [tr for tr in trades if tr[0] < t]
            if pre:
                recent = [tr for tr in pre if tr[0] >= t - 300]
                elig = [(c / n) for c, n in skill.values() if n >= 5.0]
                thr = sorted(elig)[int(0.9 * (len(elig) - 1))] if len(elig) >= 10 else None
                skilled = {w for w, (c, n) in skill.items()
                           if n >= 5.0 and thr is not None and c / n >= thr and c / n > 0.5}

                def d_of(tr):
                    _, outcome, side, _, size, wallet = tr
                    if side == "BUY":
                        d = 1 if outcome == "Up" else -1
                    else:
                        d = -1 if outcome == "Up" else 1
                    return d * size, wallet, d

                flow = [d_of(tr) for tr in recent]
                tot = sum(abs(s) for s, _, _ in flow)
                sk_flow = [(s, d) for s, w, d in flow if w in skilled]
                sk_tot = sum(abs(s) for s, _ in sk_flow)
                f1 = (sum(s for s, _ in sk_flow) / tot) if tot > 0 else 0.0
                f2 = (sum(s for s, _ in sk_flow) / sk_tot) if sk_tot > 0 else 0.0
                f3 = skew([tr[4] for tr in pre[-20:]])
                row = dict(row)
                row["x"] = row["x"] + [f1, f2, f3]
                row["sk_trades"] = [[tr[0], d_of(tr)[2]] for tr in pre
                                    if tr[0] >= t - 600 and tr[5] in skilled]
                row["pre_trades"] = [[tr[0], tr[3], tr[4]] for tr in pre[-200:]]
                out.append(row)
        # fold in any window resolutions that settled before the next decision
        res = resolutions.get(ws)
        if res:
            pending.append((res["settled"], ws, res["y"], tapes.get(ws) or []))
    # fold resolved windows into skill state in settle order, applied lazily:
    # a wallet learns a window's outcome only after that window settled
    still_pending = sorted(pending)
    for row in out:
        t = row["t"]
        while still_pending and still_pending[0][0] <= t:
            settled, ws, y, trades = still_pending.pop(0)
            if trades:
                for tr in trades:
                    _, outcome, side, _, size, wallet = tr
                    if side == "BUY":
                        ok = outcome == ("Up" if y == 1 else "Down")
                    else:
                        ok = outcome != ("Up" if y == 1 else "Down")
                    skill[wallet][0 if ok else 1] += abs(size)
    # NOTE: the loop above folded everything into the final state; to keep the
    # per-row causal view we rebuild properly below.
    skill = defaultdict(lambda: [0.0, 0.0])
    still_pending = sorted(pending)
    final = []
    for row in sorted(out, key=lambda r: r["t"]):
        t = row["t"]
        while still_pending and still_pending[0][0] <= t:
            settled, ws, y, trades = still_pending.pop(0)
            for tr in trades:
                _, outcome, side, _, size, wallet = tr
                if side == "BUY":
                    ok = outcome == ("Up" if y == 1 else "Down")
                else:
                    ok = outcome != ("Up" if y == 1 else "Down")
                entry = skill[wallet]
                entry[0 if ok else 1] += abs(size)
        # recompute features with the CURRENT skill state
        trades = tapes.get(row["ws"])
        if not trades:
            continue
        pre = [tr for tr in trades if tr[0] < row["t"]]
        if not pre:
            continue
        recent = [tr for tr in pre if tr[0] >= row["t"] - 300]
        elig = [(c / (c + n)) for c, n in [(v[0], v[1]) for v in skill.values()] if (c + n) >= 5.0]
        thr = sorted(elig)[int(0.9 * (len(elig) - 1))] if len(elig) >= 10 else None
        skilled = {w for w, (c, n) in skill.items()
                   if (c + n) >= 5.0 and thr is not None and c / (c + n) >= thr and c / (c + n) > 0.5}

        def d_of(tr):
            _, outcome, side, _, size, wallet = tr
            if side == "BUY":
                d = 1 if outcome == "Up" else -1
            else:
                d = -1 if outcome == "Up" else 1
            return d * size, wallet, d

        flow = [d_of(tr) for tr in recent]
        tot = sum(abs(s) for s, _, _ in flow)
        sk_flow = [(s, d) for s, w, d in flow if w in skilled]
        sk_tot = sum(abs(s) for s, _ in sk_flow)
        f1 = (sum(s for s, _ in sk_flow) / tot) if tot > 0 else 0.0
        f2 = (sum(s for s, _ in sk_flow) / sk_tot) if sk_tot > 0 else 0.0
        f3 = skew([tr[4] for tr in pre[-20:]])
        r2 = dict(row)
        r2["x"] = row["x"][:11] + [f1, f2, f3]
        r2["sk_trades"] = [[tr[0], d_of(tr)[2]] for tr in pre
                           if tr[0] >= row["t"] - 600 and tr[5] in skilled]
        r2["pre_trades"] = [[tr[0], tr[3], tr[4]] for tr in pre[-200:]]
        final.append(r2)
    sgt.write_json(run / "research" / "p34" / "features.json",
                   {"rows": [{k: r[k] for k in ("ws", "t", "settled", "y", "mid", "p_v3",
                                                "rate", "exponent", "x", "books",
                                                "sk_trades", "pre_trades")} for r in final],
                    "n": len(final),
                    "skilled_wallets_last_row": len(skilled)})
    print(f"feature rows written: {len(final)}")


def fit(rows, group, ridge, cutoff):
    train = [r for r in rows if r["t"] < cutoff and r["settled"] < cutoff]
    if len(train) < 200:
        raise ValueError("fewer_than_200_training_rows")
    n = GROUPS[group]
    x = np.array([r["x"][:n] for r in train])
    y = np.array([r["y"] for r in train])
    offset = np.array([r["x"][0] for r in train])
    mean, scale = x.mean(0), np.maximum(x.std(0), 1e-8)
    z = np.column_stack([np.ones(len(x)), np.clip((x - mean) / scale, -5, 5)])

    def loss(w):
        a = offset + z @ w
        value = np.sum(np.logaddexp(0, a) - y * a) + 0.5 * ridge * (w @ w)
        grad = z.T @ (expit(a) - y) + ridge * w
        return value, grad

    result = minimize(loss, np.zeros(n + 1), jac=True, method="L-BFGS-B",
                      options={"maxiter": 1000, "gtol": 1e-8, "ftol": 1e-12})
    if not result.success:
        raise ValueError("optimizer_failed: " + result.message)
    return {"group": group, "ridge": ridge, "n_features": n, "mean": mean.tolist(),
            "scale": scale.tolist(), "weights": result.x.tolist(), "cutoff": cutoff}


def predict(model, row):
    n = model["n_features"]
    z = np.clip((np.array(row["x"][:n]) - model["mean"]) / model["scale"], -5, 5)
    return float(expit(row["x"][0] + model["weights"][0] + z @ model["weights"][1:]))


def gated(row, side, large, ns, m):
    ask = row["books"][side]["asks"][0][0]
    t = row["t"]
    for ts, price, size in row["pre_trades"]:
        if size >= large and abs(price - ask) <= 0.01 and ts >= t - ns:
            return "stability"
    want = 1 if side == 0 else -1  # our direction: +1 toward Up
    for ts, d in row["sk_trades"]:
        if d != want and ts >= t - m:
            return "opposite_skill"
    return None


def run_gated(rows, probs, margin, large, ns, m, stress=0.0, legacy=False):
    out, rejected, gate_counts = [], 0, {"stability": 0, "opposite_skill": 0}
    for r, p in zip(rows, probs):
        side = sgt.signal(r, float(p), margin, legacy)
        if side is None:
            continue
        why = gated(r, side, large, ns, m)
        if why:
            gate_counts[why] += 1
            continue
        fill = sgt.walk(r, side, stress=stress)
        if fill is None:
            rejected += 1
            continue
        win = r["y"] == (1 - side)
        net = (fill["shares"] if win else 0) - fill["cost"]
        out.append({"ws": r["ws"], "side": "Up" if side == 0 else "Down",
                    "win": win, "return": net / fill["cost"], "net": net, **fill})
    return out, rejected, gate_counts


def capital_replay(rows, probs, margin, large, ns, m, stress=0.0, legacy=False):
    cash = peak = 1000.0
    outstanding, accepted = [], []
    mdd = max_outstanding = fees = 0.0

    def settle(until):
        nonlocal cash, peak, mdd, outstanding
        for t in sorted([t for t in outstanding if t["settled"] <= until],
                        key=lambda t: t["settled"]):
            cash += t["payout"]
            outstanding.remove(t)
            equity = cash + sum(t["cost"] for t in outstanding)
            peak = max(peak, equity)
            mdd = max(mdd, 1 - equity / peak)

    for r, p in zip(rows, probs):
        settle(r["t"])
        side = sgt.signal(r, float(p), margin, legacy)
        if side is None:
            continue
        if gated(r, side, large, ns, m):
            continue
        locked = sum(t["cost"] for t in outstanding)
        equity = cash + locked
        budget = min(0.01 * equity, 20.0, cash, max(0, 0.03 * equity - locked))
        fill = sgt.walk(r, side, budget=budget, stress=stress)
        if fill is None:
            continue
        payout = fill["shares"] if r["y"] == (1 - side) else 0.0
        cash -= fill["cost"]
        fees += fill["fee"]
        outstanding.append({"settled": r["settled"], "payout": payout, "cost": fill["cost"]})
        max_outstanding = max(max_outstanding, sum(t["cost"] for t in outstanding) / equity)
        accepted.append(r["ws"])
        if cash < -1e-8:
            raise AssertionError("negative_cash")
    settle(float("inf"))
    return {"initial_cash": 1000.0, "final_cash": cash, "net": cash - 1000,
            "settlement_drawdown": mdd, "trades": len(accepted), "fees": fees}


def stats(ts, days):
    days = sorted(set(days))
    counts = np.array([sum(t["ws"] // DAY == d for t in ts) for d in days])
    totals = np.array([sum(t["return"] for t in ts if t["ws"] // DAY == d) for d in days])
    out = {"trades": len(ts), "days": len(days),
           "active_days": int(np.count_nonzero(counts)),
           "win_rate": sum(t["win"] for t in ts) / len(ts) if ts else None,
           "mean_return": sum(t["return"] for t in ts) / len(ts) if ts else None,
           "net_flat_20": sum(t["net"] for t in ts),
           "fees_flat_20": sum(t["fee"] for t in ts)}
    if len(days) >= 2 and len(ts) >= 2:
        rng = np.random.default_rng(20261015)
        idx = rng.integers(0, len(days), size=(10000, len(days)))
        den = counts[idx].sum(1)
        samples = totals[idx].sum(1)[den > 0] / den[den > 0]
        out["day_cluster_ci95"] = np.quantile(samples, [0.025, 0.975]).tolist()
    else:
        out["day_cluster_ci95"] = None
    return out


def score(run):
    feat = json.loads((run / "research" / "p34" / "features.json").read_text())
    rows = feat["rows"]
    val = [r for r in rows
           if sgt.VALID_START <= r["t"] < TEST_START and r["settled"] < TEST_START]
    test = [r for r in rows if r["t"] >= TEST_START]
    print(f"rows: {len(rows)}  selection: {len(val)}  test: {len(test)}")

    # stage 1: feature group/ridge/margin on selection rows only
    scores = []
    for group in GROUPS:
        for ridge in (10, 100):
            models = {d: fit(rows, group, ridge, d) for d in
                      (sgt.VALID_START, sgt.VALID_START + DAY)}
            pred = [predict(models[int(r["t"]) // DAY * DAY], r) for r in val]
            for margin in (0.0, 0.02, 0.05):
                ts, rejected, _ = run_gated(val, pred, margin, large=10**9, ns=0, m=0)
                st = stats(ts, [sgt.VALID_START // DAY, sgt.VALID_START // DAY + 1])
                eligible = st["trades"] >= 40 and all(
                    sum(t["ws"] // DAY == d for t in ts) >= 10
                    for d in (sgt.VALID_START // DAY, sgt.VALID_START // DAY + 1))
                scores.append({"name": f"{group}_r{ridge}_m{margin:.2f}", "group": group,
                               "ridge": ridge, "margin": margin, "eligible": eligible, **st})
    eligible = sorted([s for s in scores if s["eligible"]],
                      key=lambda s: (-sum(math.log1p(0.01 * t["return"]) for t in [0]) ,)) if False else \
                sorted([s for s in scores if s["eligible"]],
                       key=lambda s: (-(s["net_flat_20"] or 0), s["name"]))
    if not eligible:
        raise ValueError("no_policy_meets_validation_sample_requirement")
    best = eligible[0]
    print("stage1 winner:", best["name"], "net", best["net_flat_20"])

    # stage 2: gate parameters on selection rows only
    model = fit(rows, best["group"], best["ridge"], TEST_START)
    val_pred = [predict(model, r) for r in val]
    gate_scores = []
    for large in (100, 300):
        for ns in (15, 30, 60):
            for m in (120, 300):
                ts, _, _ = run_gated(val, val_pred, best["margin"], large, ns, m)
                st = stats(ts, [sgt.VALID_START // DAY, sgt.VALID_START // DAY + 1])
                gate_scores.append({"large": large, "ns": ns, "m": m,
                                    "eligible": st["trades"] >= 40, **st})
    g_elig = sorted([g for g in gate_scores if g["eligible"]],
                    key=lambda g: (-(g["net_flat_20"] or 0), g["ns"], g["m"]))
    gate = g_elig[0] if g_elig else {"large": 10**9, "ns": 0, "m": 0}
    print("stage2 gate:", {k: gate[k] for k in ("large", "ns", "m")})

    # test segment: fresh replay, never seen during selection
    test_pred = [predict(model, r) for r in test]
    days = sorted({r["ws"] // DAY for r in test})
    ts, rejected, gc = run_gated(test, test_pred, best["margin"],
                                 gate["large"], gate["ns"], gate["m"])
    cand_st = stats(ts, days)
    cand_cap = capital_replay(test, test_pred, best["margin"],
                              gate["large"], gate["ns"], gate["m"])

    # v3g champion on the SAME rows (legacy side/trigger, recorded p_v3)
    v3_ts, v3_rej, _ = run_gated(test, [r["p_v3"] for r in test], 0.0,
                                 10**9, 0, 0, legacy=True)
    v3_st = stats(v3_ts, days)
    v3_cap = capital_replay(test, [r["p_v3"] for r in test], 0.0,
                            10**9, 0, 0, legacy=True)

    verdict = ("PASS" if cand_cap["net"] > 0 and cand_cap["settlement_drawdown"] <= v3_cap["settlement_drawdown"]
               else "FAIL")
    out = {
        "created_from_code_sha256": sha(Path(__file__).read_bytes()),
        "ledger_sha256": sgt.EXPECTED_SHA,
        "test_start": TEST_START, "test_start_utc": sgt.stamp(TEST_START),
        "validation_window": {"first": sgt.stamp(test[0]["t"]), "last": sgt.stamp(test[-1]["t"]),
                              "rows": len(test), "days": len(days)},
        "selection": {"winner": best["name"], "group": best["group"], "ridge": best["ridge"],
                      "margin": best["margin"], "gate": {k: gate[k] for k in ("large", "ns", "m")},
                      "rows": len(val)},
        "candidate": {"flat_20": {**cand_st, "rejected_fills": rejected, "gates": gc},
                      "capital": cand_cap},
        "v3g_same_rows": {"flat_20": {**v3_st, "rejected_fills": v3_rej},
                          "capital": v3_cap},
        "verdict": verdict}
    sgt.write_json(run / "research" / "p34" / "p34_result.json", out)
    print(json.dumps({"candidate_capital": cand_cap, "v3g_capital": v3_cap,
                      "candidate_win_rate": cand_st["win_rate"],
                      "v3g_win_rate": v3_st["win_rate"],
                      "candidate_trades": cand_st["trades"], "v3g_trades": v3_st["trades"],
                      "verdict": verdict}, indent=2))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["build", "score"])
    ap.add_argument("--run", default=str(ROOT))
    args = ap.parse_args()
    run = Path(args.run)
    if args.cmd == "build":
        build(run)
    else:
        score(run)


if __name__ == "__main__":
    main()
