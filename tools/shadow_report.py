"""Score the shadow ledger written by tools/shadow_recorder.py.

Every number here comes from real order-book asks at decision time and
Polymarket's official (Chainlink-settled) resolution. Fees use the per-market
feeSchedule recorded with each decision: fee = shares * rate * (p * (1 - p)) ** exponent.

    python3 tools/shadow_report.py [--ledger shadow/ledger.jsonl] [--bankroll 1000]
"""
import argparse, json, os, random, statistics

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TARGET_BETS = 1000


def fee_per_share(price, sched):
    sched = sched or {"rate": 0.07, "exponent": 1}
    return sched.get("rate", 0.07) * (price * (1 - price)) ** sched.get("exponent", 1)


def walk(asks, usd, sched):
    """Shares, spend and fee for buying `usd` notional across the recorded levels."""
    shares = spent = fee = 0.0
    for price, size in asks:
        take = min(size, (usd - spent) / price)
        if take <= 0:
            break
        shares += take
        spent += take * price
        fee += take * fee_per_share(price, sched)
        if spent >= usd - 1e-9:
            break
    return shares, spent, fee


def load(path):
    dec, res = {}, {}
    with open(path) as fh:
        for line in fh:
            r = json.loads(line)
            if r["kind"] == "decision":
                dec[r["win_start"]] = r
            elif r["kind"] == "resolution":
                res[r["win_start"]] = r
    return dec, res


def ci(xs, n=10000):
    if len(xs) < 2:
        return (float("nan"), float("nan"))
    rng = random.Random(0)
    means = sorted(statistics.fmean(rng.choices(xs, k=len(xs))) for _ in range(n))
    return means[int(0.025 * n)], means[int(0.975 * n)]


def summarize(name, rets, wins):
    if not rets:
        print(f"  {name:<34} no bets")
        return
    lo, hi = ci(rets)
    print(f"  {name:<34} bets={len(rets):5d}  WR={100 * sum(wins) / len(wins):5.1f}%  "
          f"ROI/bet={100 * statistics.fmean(rets):+6.1f}%  95% CI [{100 * lo:+.1f}%, {100 * hi:+.1f}%]")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ledger", default=os.path.join(ROOT, "shadow", "ledger.jsonl"))
    ap.add_argument("--bankroll", type=float, default=1000.0)
    args = ap.parse_args()
    dec, res = load(args.ledger)

    scored = [d for ws, d in sorted(dec.items()) if "p_cal" in d and res.get(ws, {}).get("official")]
    skips = [d.get("skip") for d in dec.values() if "p_cal" not in d]
    if not dec:
        print("ledger is empty")
        return
    first, last = min(dec), max(dec)
    days = (last - first + 300) / 86400
    print(f"windows recorded: {len(dec)} over {days:.2f} days; scored (resolved): {len(scored)}; "
          f"skipped: {len(skips)} {dict((s, skips.count(s)) for s in set(skips))}")
    label_mismatch = sum(1 for d in scored if res[d['win_start']]['binance'] not in
                         (None, res[d['win_start']]['official']))
    print(f"Binance label != official Polymarket result: {label_mismatch}/{len(scored)}")

    stale_r, stale_w, best_r, best_w, vw_r, vw_w, gaps, thin = [], [], [], [], [], [], [], 0
    bets = []
    for d in scored:
        won_side = res[d["win_start"]]["official"]
        sched = (d.get("market") or {}).get("feeSchedule")
        st, lv = d.get("stale") or {}, d.get("live") or {}
        if st.get("bet"):
            w = st["side"] == won_side
            stale_r.append((1 / st["fill"] - 1 if w else -1) - 0.0125)
            stale_w.append(w)
            ask = d["best_ask"].get(st["side"])
            if ask is not None:
                gaps.append(ask - (st["fill"] - 0.02))
        if lv.get("bet"):
            w = lv["side"] == won_side
            p = lv["fill"]
            best_r.append((1 / p - 1 if w else -1) - fee_per_share(p, sched) / p)
            best_w.append(w)
            shares, spent, fee = walk(d["books"][lv["side"]]["asks"], 20.0, sched)
            if spent < 20.0 - 1e-6:
                thin += 1
            if spent > 0:
                pnl = (shares if w else 0.0) - spent - fee
                vw_r.append(pnl / spent)
                vw_w.append(w)
                bets.append((d["win_start"], lv["prob"], spent / shares, w, sched, d["books"][lv["side"]]["asks"]))

    print("\nPer-bet results (resolved by Polymarket):")
    summarize("backtest rule @ stale price (claim)", stale_r, stale_w)
    summarize("live rule @ best ask, real fee", best_r, best_w)
    summarize("live rule @ $20 book walk, real fee", vw_r, vw_w)
    if gaps:
        print(f"  real ask - stale history price on stale-rule bets: mean {statistics.fmean(gaps):+.3f}, "
              f"median |gap| {statistics.median(abs(g) for g in gaps):.3f}")
    print(f"  book too thin to fill $20 at decision: {thin}/{len(vw_r)}")

    # Repo sizing (2% of wallet, $20 cap, 0.1 Kelly) on the real book
    bal = peak = args.bankroll
    mdd = 0.0
    for _, prob, vwap, w, sched, asks in bets:
        b = 1 / vwap - 1
        kelly = max(0.0, (prob * b - (1 - prob)) / b) * 0.10
        stake = min(max(1.0, min(bal * 0.02, bal * kelly, 20.0)), bal)
        shares, spent, fee = walk(asks, stake, sched)
        bal += (shares if w else 0.0) - spent - fee
        peak = max(peak, bal)
        mdd = max(mdd, (peak - bal) / peak)
    print(f"\n${args.bankroll:,.0f} bankroll, repo sizing, real book: final ${bal:,.2f} "
          f"({bal - args.bankroll:+,.2f}), max drawdown {100 * mdd:.1f}%")
    if days > 0 and len(bets) >= TARGET_BETS:
        print(f"  naive 90-day extrapolation: {(bal - args.bankroll) * 90 / days:+,.0f} "
              f"(only meaningful once the CI below excludes zero)")

    lo, _ = ci(vw_r)
    if len(vw_r) < TARGET_BETS:
        verdict = f"NOT ENOUGH DATA ({len(vw_r)}/{TARGET_BETS} live-rule bets)"
    elif lo > 0:
        verdict = "EDGE SURVIVES real asks and fees (95% CI lower bound > 0)"
    else:
        verdict = "NO PROVEN EDGE (95% CI includes zero or loss)"
    print(f"\nVerdict: {verdict}")


if __name__ == "__main__":
    main()
