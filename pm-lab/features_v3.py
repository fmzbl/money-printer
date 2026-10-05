"""
Feature engineering v3 for the Polymarket BTC 5-min Up/Down task.

Improvements over features_v2:
- vectorised trade-window stats (no per-trade python loops)
- order-book depth features: spread, depth-weighted mid, depth imbalance,
  depth deviation from 0.5
- BTC microstructure: EWMA return, distance-to-prior-close, 1h/6h
  volatility, momentum z-score vs trailing 1h
- trade-flow: trade-volume skew, notional flow skew, flow accel
- richer regime: last-10/30 up rate, streak, cyclical time features
- strictly no-lookahead: every feature uses data with ts <= win_start+120
"""
import os, json
import numpy as np
import pandas as pd

IN_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data_history.jsonl")
OUT_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "features_v3.parquet")

ENTRY_TIME = 120
BB_P = 20
BB_STD = 2.5


def load_rows():
    rows = []
    with open(IN_PATH) as f:
        for ln in f:
            try:
                r = json.loads(ln)
            except json.JSONDecodeError:
                continue
            if r.get("outcome") in ("Up", "Down"):
                rows.append(r)
    rows.sort(key=lambda r: r["win_start"])
    return rows


def _at(hist, t):
    last = None
    for ts, p in hist:
        if ts <= t:
            last = p
        else:
            break
    return last


def hist_stats_vec(hist, t_start, t_end):
    """Stats on trade (ts, price) pairs in [t_start, t_end], vectorised."""
    if not hist:
        return dict(n=0, last_dt=999.0, std=0.0, rng=0.0, drift=0.0,
                    accel=0.0, vol=0.0, last_p=0.0,
                    depth=0.0)
    arr = np.asarray(hist, dtype=np.float64)
    m = (arr[:, 0] >= t_start) & (arr[:, 0] <= t_end)
    a = arr[m]
    n = len(a)
    if n == 0:
        return dict(n=0, last_dt=999.0, std=0.0, rng=0.0, drift=0.0,
                    accel=0.0, vol=0.0, last_p=0.0, depth=0.0)
    ts = a[:, 0]
    p = a[:, 1]
    last_dt = float(t_end - ts[-1])
    std = float(np.std(p)) if n > 1 else 0.0
    rng = float(p.max() - p.min())
    drift = float(p[-1] - p[0])
    mid = n // 2
    accel = float((p[-1] - p[mid]) - (p[mid] - p[0])) if mid >= 2 else 0.0
    last_p = float(p[-1])
    depth = float(np.mean(p))
    return dict(n=n, last_dt=last_dt, std=std, rng=rng, drift=drift,
                accel=accel, vol=n, last_p=last_p, depth=depth)


def _bb(prior_closes, cur):
    if len(prior_closes) < BB_P:
        return dict(bb_pct_b=0.5, bb_width=0.0, bb_signal=0, bb_sma_dist=0.0, bb_in_bands=1)
    w = np.array(prior_closes[-BB_P:])
    sma = float(w.mean())
    std = float(w.std())
    if std == 0:
        return dict(bb_pct_b=0.5, bb_width=0.0, bb_signal=0, bb_sma_dist=0.0, bb_in_bands=1)
    upper = sma + BB_STD * std
    lower = sma - BB_STD * std
    pct_b = (cur - lower) / (upper - lower)
    signal = -1 if cur > upper else (1 if cur < lower else 0)
    return dict(bb_pct_b=pct_b, bb_width=(upper - lower) / sma,
                bb_signal=signal, bb_sma_dist=(cur - sma) / sma,
                bb_in_bands=int(lower <= cur <= upper))


def build_features(rows):
    prior_closes = []
    prev_outcomes = []
    out = []
    for r in rows:
        ws = r["win_start"]
        m1 = r.get("m1") or []
        if len(m1) < 2:
            prior_closes.append(r.get("btc_close", r.get("btc_open", 0)))
            if "outcome" in r:
                prev_outcomes.append(1 if r["outcome"] == "Up" else 0)
            continue

        m0, m1b = m1[0], m1[1]
        ret_0_60 = m0["close"] / m0["open"] - 1
        ret_60_120 = m1b["close"] / m0["close"] - 1
        ret_0_120 = m1b["close"] / m0["open"] - 1
        high_sofar = max(m0["high"], m1b["high"])
        low_sofar = min(m0["low"], m1b["low"])
        rng = (high_sofar - low_sofar) / m0["open"] if m0["open"] > 0 else 0
        pos = (m1b["close"] - low_sofar) / (high_sofar - low_sofar) if high_sofar > low_sofar else 0.5
        vol_ratio = (m0["vol"] + m1b["vol"]) / max(1e-9, m0["vol"])

        up_hist = r.get("up_hist", [])
        dn_hist = r.get("down_hist", [])
        up_at_120 = _at(up_hist, ws + ENTRY_TIME)
        dn_at_120 = _at(dn_hist, ws + ENTRY_TIME)
        if up_at_120 is None or dn_at_120 is None:
            prior_closes.append(m1b["close"])
            if "outcome" in r:
                prev_outcomes.append(1 if r["outcome"] == "Up" else 0)
            continue

        up_stats = hist_stats_vec(up_hist, ws, ws + ENTRY_TIME)
        dn_stats = hist_stats_vec(dn_hist, ws, ws + ENTRY_TIME)

        # order book depth features
        price_sum = up_at_120 + dn_at_120
        spread = abs(up_at_120 - dn_at_120)
        mid = (up_at_120 + dn_at_120) / 2
        depth_imb = (up_stats["depth"] - dn_stats["depth"]) / max(1e-9, up_stats["depth"] + dn_stats["depth"])
        depth_mid_dev = mid - 0.5

        # trade flow
        total_trades = up_stats["n"] + dn_stats["n"]
        trade_skew = (up_stats["n"] - dn_stats["n"]) / max(1, total_trades)
        up_arr = np.asarray(up_hist, dtype=np.float64)
        up_in = up_arr[(up_arr[:, 0] >= ws) & (up_arr[:, 0] <= ws + ENTRY_TIME)]
        up_flow = float(up_in[:, 1].sum()) if len(up_in) else 0.0
        dn_arr = np.asarray(dn_hist, dtype=np.float64)
        dn_in = dn_arr[(dn_arr[:, 0] >= ws) & (dn_arr[:, 0] <= ws + ENTRY_TIME)]
        dn_flow = float(dn_in[:, 1].sum()) if len(dn_in) else 0.0
        flow_skew = (up_flow - dn_flow) / max(1e-9, up_flow + dn_flow)
        coherence = 1 if (up_stats["drift"] > 0) != (dn_stats["drift"] > 0) else 0

        # BTC microstructure
        ewma = (0.3 * m0["close"] + 0.7 * m1b["close"]) / m0["open"] - 1
        prior_close = prior_closes[-1] if prior_closes else m0["open"]
        dist_prior = (m1b["close"] - prior_close) / prior_close if prior_close else 0
        if len(prior_closes) >= 12:
            pc = np.array(prior_closes[-12:])
            rets = pc[1:] / pc[:-1] - 1
            vol_1h = float(np.std(rets))
            vol_6h = float(np.std(np.array(prior_closes[-60:][1:]) / np.array(prior_closes[-60:][:-1]) - 1)) if len(prior_closes) >= 60 else vol_1h
        else:
            vol_1h = 0.0
            vol_6h = 0.0
        z_mom = (ret_0_120 / vol_1h) if vol_1h > 1e-9 else 0.0

        bb = _bb(prior_closes, m0["open"])

        # regime
        recent_up_10 = float(np.mean(prev_outcomes[-10:])) if len(prev_outcomes) >= 3 else 0.5
        recent_up_30 = float(np.mean(prev_outcomes[-30:])) if len(prev_outcomes) >= 10 else 0.5
        streak = 0
        if prev_outcomes:
            last = prev_outcomes[-1]
            streak = 0
            for v in reversed(prev_outcomes):
                if v == last:
                    streak += 1
                else:
                    break

        dt = pd.Timestamp(ws, unit="s", tz="UTC")
        hod = dt.hour
        dom = dt.weekday()
        minute = dt.minute
        hod_sin, hod_cos = np.sin(2 * np.pi * hod / 24), np.cos(2 * np.pi * hod / 24)
        dom_sin, dom_cos = np.sin(2 * np.pi * dom / 7), np.cos(2 * np.pi * dom / 7)

        feat = {
            "win_start": ws,
            "outcome_up": 1 if r.get("outcome") == "Up" else 0,
            "btc_open": m0["open"],
            "btc_close": r.get("btc_close"),
            # BTC micro
            "ret_0_60": ret_0_60, "ret_60_120": ret_60_120, "ret_0_120": ret_0_120,
            "btc_range_sofar": rng, "btc_pos_in_range": pos,
            "vol_1m_0": m0["vol"], "vol_1m_1": m1b["vol"], "vol_ratio_1v0": vol_ratio,
            "ewma_ret": ewma, "dist_prior_close": dist_prior,
            "vol_1h": vol_1h, "vol_6h": vol_6h, "z_mom": z_mom,
            # poly price snapshots
            "up_at_120": up_at_120, "dn_at_120": dn_at_120,
            "up_at_60": _at(up_hist, ws + 60) or up_at_120,
            "up_at_30": _at(up_hist, ws + 30) or up_at_120,
            "up_trend_0_60": (up_at_120 - _at(up_hist, ws + 30)) if _at(up_hist, ws + 30) else 0,
            "up_trend_0_120": (up_at_120 - _at(up_hist, ws + 30)) if _at(up_hist, ws + 30) else 0,
            # order book
            "price_sum": price_sum, "price_sum_dev": price_sum - 1.0,
            "spread": spread, "mid": mid, "mid_dev": mid - 0.5,
            "depth_imb": depth_imb, "depth_mid_dev": depth_mid_dev,
            # flow
            "up_std_0_120": up_stats["std"], "up_range_0_120": up_stats["rng"],
            "up_n_trades": up_stats["n"], "up_last_trade_dt": up_stats["last_dt"],
            "up_accel_0_120": up_stats["accel"],
            "dn_std_0_120": dn_stats["std"], "dn_range_0_120": dn_stats["rng"],
            "dn_n_trades": dn_stats["n"], "dn_last_trade_dt": dn_stats["last_dt"],
            "dn_accel_0_120": dn_stats["accel"], "dn_trend_0_120": dn_stats["drift"],
            "total_trades": total_trades, "trade_skew": trade_skew,
            "up_flow": up_flow, "dn_flow": dn_flow, "flow_skew": flow_skew,
            "price_move_coherence": coherence,
            # regime
            "recent_up_rate_10": recent_up_10, "recent_up_rate_30": recent_up_30,
            "streak": streak,
            # time
            "hour": hod, "dow": dom, "min_of_day": hod * 60 + minute,
            "hod_sin": hod_sin, "hod_cos": hod_cos, "dom_sin": dom_sin, "dom_cos": dom_cos,
            # BB
            **bb,
        }
        out.append(feat)

        prior_closes.append(m1b["close"])
        if "outcome" in r:
            prev_outcomes.append(1 if r["outcome"] == "Up" else 0)
    return out


def main():
    rows = load_rows()
    print(f"Read {len(rows):,} resolved history rows")
    feats = build_features(rows)
    df = pd.DataFrame(feats)
    print(f"features: {df.shape[0]:,} rows x {df.shape[1]} cols")
    print(f"outcome_up mean: {df['outcome_up'].mean():.4f}")
    df.to_parquet(OUT_PATH, index=False)
    print(f"→ {OUT_PATH}")


if __name__ == "__main__":
    main()
