"""Out-of-sample replay of the v3 model on windows after its training data ended,
priced at real executed trades instead of the stale 1-minute history price.

For each btc-updown-5m window in [--start, now - 10min]:
- features are rebuilt exactly as training did (features_v3.build_features over
  Binance 1m bars + CLOB /prices-history), and model_v3.pkl is scored;
- the "stale" decision uses up_at_120 + 0.02, as backtest_fees_v3.py does;
- the "executable" decision uses, per side, the first taker BUY trade at or after
  t+122s (when a live bot could act) from data-api.polymarket.com/trades;
- outcomes are Polymarket's official settled result (Gamma outcomePrices).

Raw per-window API responses are cached under shadow/replay_cache/ so reruns are
cheap. Read-only public endpoints; no wallet or order path.

    /home/facu/code/pm-lab/.venv/bin/python tools/recent_replay.py --start 2026-09-21
"""
import argparse, json, os, random, statistics, sys, time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools"))
import shadow_recorder as sr  # noqa: E402  (shares model load, HTTP, rule, features)

DATA_API = "https://data-api.polymarket.com/trades"
CACHE = os.path.join(ROOT, "shadow", "replay_cache")
DECIDE_AT, PRICE_HORIZON = 122, 30   # first trade within [t+122, t+152]
CONTEXT = sr.CONTEXT_WINDOWS * sr.WIN


def trades_until(cond, ws):
    """Taker trades for the market, paging back (newest first) past t+DECIDE_AT."""
    out = []
    for offset in range(0, 3000, 500):
        page = sr.get(DATA_API, market=cond, limit=500, offset=offset, takerOnly="true")
        out.extend(page)
        if len(page) < 500 or min(t["timestamp"] for t in page) <= ws + DECIDE_AT:
            break
    return out


def fetch_window(ws):
    path = os.path.join(CACHE, f"{ws}.json")
    if os.path.exists(path):
        with open(path) as f:
            return json.load(f)
    rec = {"win_start": ws}
    try:
        market = sr.fetch_market(ws)
        if market is None:
            rec["skip"] = "no_market"
        else:
            m = market["raw"]
            prices = json.loads(m.get("outcomePrices") or "[]")
            outcomes = json.loads(m.get("outcomes", "[]"))
            official = None
            if m.get("closed") and len(prices) == 2:
                p = dict(zip(outcomes, (float(x) for x in prices)))
                official = "Up" if p.get("Up") == 1.0 else "Down" if p.get("Down") == 1.0 else None
            tok = market["tokens"]
            trades = trades_until(m["conditionId"], ws)
            rec.update(
                official=official, fee_schedule=m.get("feeSchedule"),
                up_hist=sr.price_history(tok["Up"], ws, ws + 310),
                down_hist=sr.price_history(tok["Down"], ws, ws + 310),
                trades=[[t["timestamp"], t["outcome"], t["side"], float(t["price"]), float(t["size"])]
                        for t in trades if ws + 60 <= t["timestamp"] <= ws + DECIDE_AT + PRICE_HORIZON])
    except Exception as e:  # noqa: BLE001 - recorded, not cached, retried next run
        rec["skip"] = f"error: {type(e).__name__}: {e}"
        return rec
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        json.dump(rec, f)
    os.replace(tmp, path)
    return rec


def bulk_klines(interval, start, end, step):
    out, t = {}, start
    while t < end:
        rows = sr.get(sr.BINANCE, symbol="BTCUSDT", interval=interval,
                      startTime=t * 1000, endTime=end * 1000, limit=1000)
        if not rows:
            break
        for r in rows:
            out[int(r[0]) // 1000] = r
        t = int(rows[-1][0]) // 1000 + step
    return out


def first_buy(trades, outcome, ws):
    """(price, delay_s, usd_at_or_below_price+0.01) of the first taker BUY at/after t+122."""
    buys = sorted((t for t in trades if t[1] == outcome and t[2] == "BUY" and t[4] > 0
                   and t[0] >= ws + DECIDE_AT), key=lambda t: t[0])
    if not buys:
        return None
    price = buys[0][3]
    usd = sum(t[3] * t[4] for t in buys if t[3] <= price + 0.01 and t[0] <= buys[0][0] + 10)
    return price, buys[0][0] - ws, usd


def ci(xs, n=10000):
    rng = random.Random(0)
    means = sorted(statistics.fmean(rng.choices(xs, k=len(xs))) for _ in range(n))
    return means[int(0.025 * n)], means[int(0.975 * n)]


def report(name, rets, wins):
    if len(rets) < 2:
        print(f"  {name:<40} bets={len(rets)}")
        return
    lo, hi = ci(rets)
    print(f"  {name:<40} bets={len(rets):5d}  WR={100 * statistics.fmean(wins):5.1f}%  "
          f"ROI/bet={100 * statistics.fmean(rets):+6.1f}%  95% CI [{100 * lo:+.1f}%, {100 * hi:+.1f}%]")


def simulate(bets, bankroll):
    """Repo sizing (2% of wallet, $20 cap, 0.1 Kelly), flat fill at the trade price."""
    bal = peak = bankroll
    mdd = 0.0
    for prob, fill, won, sched in bets:
        b = 1 / fill - 1
        kelly = max(0.0, (prob * b - (1 - prob)) / b) * 0.10
        stake = min(max(1.0, min(bal * 0.02, bal * kelly, 20.0)), bal)
        fee = stake * sr_fee(fill, sched)
        bal += (stake / fill - stake - fee) if won else (-stake - fee)
        peak = max(peak, bal)
        mdd = max(mdd, (peak - bal) / peak)
    return bal, mdd


def sr_fee(price, sched):
    """Fee as a fraction of stake: rate * (p(1-p))^exp per share / p per share."""
    sched = sched or {"rate": 0.07, "exponent": 1}
    return sched.get("rate", 0.07) * (price * (1 - price)) ** sched.get("exponent", 1) / price


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--start", default="2026-09-21")
    ap.add_argument("--workers", type=int, default=6)
    ap.add_argument("--bankroll", type=float, default=1000.0)
    args = ap.parse_args()
    os.makedirs(CACHE, exist_ok=True)

    start = int(datetime.strptime(args.start, "%Y-%m-%d").replace(tzinfo=timezone.utc).timestamp())
    end = (int(time.time()) - 600) // sr.WIN * sr.WIN
    wins = list(range(start, end, sr.WIN))
    model, iso, features = sr.load_model()
    print(f"replaying {len(wins)} windows {args.start} .. {datetime.fromtimestamp(end, timezone.utc):%Y-%m-%d %H:%M} UTC",
          flush=True)

    k1 = bulk_klines("1m", start - CONTEXT, end + 300, 60)
    k5 = bulk_klines("5m", start - CONTEXT, end + 300, 300)
    t0, done, recs = time.time(), 0, {}
    with ThreadPoolExecutor(args.workers) as ex:
        for rec in ex.map(fetch_window, wins):
            recs[rec["win_start"]] = rec
            done += 1
            if done % 500 == 0:
                print(f"  fetched {done}/{len(wins)} ({time.time() - t0:.0f}s)", flush=True)

    # One sequential build, exactly like training (prior closes / outcomes carry over).
    rows = []
    for w in range(start - CONTEXT, end, sr.WIN):
        if w not in k5 or w not in k1 or w + 60 not in k1:
            continue
        o, c = float(k5[w][1]), float(k5[w][4])
        r = recs.get(w, {})
        rows.append({"win_start": w, "btc_open": o, "btc_close": c, "outcome": "Up" if c > o else "Down",
                     "m1": [sr.bar(k1[w]), sr.bar(k1[w + 60])],
                     "up_hist": r.get("up_hist") or [], "down_hist": r.get("down_hist") or []})
    feats = {f["win_start"]: f for f in sr.build_features(rows) if f["win_start"] >= start}

    errors = sum(1 for r in recs.values() if str(r.get("skip", "")).startswith("error"))
    stale_r, stale_w, ex_r, ex_w, sim_bets, delays, gaps = [], [], [], [], [], [], []
    no_trade = scored = mismatch = 0
    y, ps = [], []
    for w in wins:
        r, f = recs.get(w, {}), feats.get(w)
        if not f or not r.get("official"):
            continue
        scored += 1
        x = np.nan_to_num(np.array([[0.0 if f.get(k) is None else f[k] for k in features]], dtype=float))
        p = float(iso.transform([model.predict_proba(x)[0][1]])[0])
        won_side, sched = r["official"], r.get("fee_schedule")
        mismatch += (f["outcome_up"] == 1) != (won_side == "Up")
        y.append(won_side == "Up")
        ps.append(p)

        st = sr.rule(p, min(0.99, f["up_at_120"] + sr.SLIP), min(0.99, f["dn_at_120"] + sr.SLIP))
        if st and st["bet"]:
            win = st["side"] == won_side
            stale_r.append((1 / st["fill"] - 1 if win else -1) - 0.0125)
            stale_w.append(win)

        up, dn = first_buy(r["trades"], "Up", w), first_buy(r["trades"], "Down", w)
        if not up or not dn:
            no_trade += 1
            continue
        lv = sr.rule(p, up[0], dn[0])
        if lv and lv["bet"]:
            win = lv["side"] == won_side
            fill = lv["fill"]
            ex_r.append((1 / fill - 1 if win else -1) - sr_fee(fill, sched))
            ex_w.append(win)
            sim_bets.append((lv["prob"], fill, win, sched))
            delays.append((up if lv["side"] == "Up" else dn)[1] - DECIDE_AT)
            ref = f["up_at_120"] if lv["side"] == "Up" else f["dn_at_120"]
            gaps.append(fill - ref)

    from sklearn.metrics import roc_auc_score
    days = len(wins) * sr.WIN / 86400
    print(f"\nwindows: {len(wins)} ({days:.1f} days); scored with official result: {scored}; "
          f"fetch errors: {errors}; no taker trade on a side after t+122: {no_trade}")
    print(f"Binance label != official result: {mismatch}/{scored} ({100 * mismatch / max(1, scored):.1f}%)")
    if len(set(y)) > 1:
        print(f"model AUC on these out-of-sample windows: {roc_auc_score(y, ps):.4f} (backtest OOS: 0.772)")
    print("\nPer-bet results (official Polymarket outcomes):")
    report("backtest rule @ stale price, 1.25% fee", stale_r, stale_w)
    report("same rule @ real trade price, real fee", ex_r, ex_w)
    if delays:
        print(f"  trade used was {statistics.median(delays):.0f}s after t+122 (median); "
              f"real price - stale price: median {statistics.median(gaps):+.3f}")
    if sim_bets:
        bal, mdd = simulate(sim_bets, args.bankroll)
        print(f"\n${args.bankroll:,.0f} with repo sizing at real trade prices over {days:.1f} days: "
              f"${bal:,.2f} ({bal - args.bankroll:+,.2f}), max drawdown {100 * mdd:.1f}%")
        lo, hi = ci(ex_r)
        verdict = ("EDGE SURVIVES real prices and fees" if lo > 0 else
                   "LOSES MONEY at real prices" if hi < 0 else "NO PROVEN EDGE (CI includes zero)")
        print(f"Verdict: {verdict}")


if __name__ == "__main__":
    main()
