"""
Train calibrated LightGBM with walk-forward validation (v3).

- LightGBM + isotonic calibration
- Walk-forward: rolling 15d train / 2d val / 3d test, slide 3d
- Per-fold AUC, Brier, and calibrated accuracy at threshold
- Per-week stability: split OOS predictions into ISO weeks, report
  per-week AUC, calibrated accuracy, and calibrated win-rate of
  high-confidence side picks
- Saves final full-data model + fold stats + weekly stats
"""
import os, pickle, json
import numpy as np
import pandas as pd
import lightgbm as lgb
from sklearn.isotonic import IsotonicRegression
from sklearn.metrics import roc_auc_score, brier_score_loss, log_loss

IN_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "features_v3.parquet")
MODEL_OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "model_v3.pkl")
PRED_OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "predictions_v3.parquet")
STATS_OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "walkforward_stats_v3.json")

FEATURES = [
    "ret_0_60", "ret_60_120", "ret_0_120",
    "btc_range_sofar", "btc_pos_in_range",
    "vol_1m_0", "vol_1m_1", "vol_ratio_1v0",
    "ewma_ret", "dist_prior_close", "vol_1h", "vol_6h", "z_mom",
    "up_at_120", "dn_at_120", "up_at_60", "up_at_30",
    "up_trend_0_60", "up_trend_0_120",
    "price_sum", "price_sum_dev", "spread", "mid", "mid_dev",
    "depth_imb", "depth_mid_dev",
    "up_std_0_120", "up_range_0_120", "up_n_trades",
    "up_last_trade_dt", "up_accel_0_120",
    "dn_std_0_120", "dn_range_0_120", "dn_n_trades",
    "dn_last_trade_dt", "dn_accel_0_120", "dn_trend_0_120",
    "total_trades", "trade_skew", "up_flow", "dn_flow", "flow_skew",
    "price_move_coherence",
    "recent_up_rate_10", "recent_up_rate_30", "streak",
    "hour", "dow", "min_of_day", "hod_sin", "hod_cos", "dom_sin", "dom_cos",
    "bb_pct_b", "bb_width", "bb_signal", "bb_sma_dist", "bb_in_bands",
]

LGB_PARAMS = dict(
    objective="binary",
    learning_rate=0.02,
    num_leaves=31,
    min_data_in_leaf=40,
    max_depth=-1,
    feature_fraction=0.85,
    bagging_fraction=0.85,
    bagging_freq=5,
    lambda_l1=0.1,
    lambda_l2=0.1,
    verbose=-1,
    n_estimators=400,
)


def train_and_calibrate(X_tr, y_tr, X_val, y_val):
    lgbm = lgb.LGBMClassifier(**LGB_PARAMS)
    lgbm.fit(X_tr, y_tr, eval_set=[(X_val, y_val)],
             callbacks=[lgb.early_stopping(30, verbose=False)])
    val_proba = lgbm.predict_proba(X_val)[:, 1]
    iso = IsotonicRegression(out_of_bounds="clip").fit(val_proba, y_val)
    return lgbm, iso


def weekly_stats(pred_df, threshold=0.60):
    """Per-ISO-week stats: AUC, cal accuracy, WR of high-conf side picks."""
    df = pred_df.copy()
    df["date"] = pd.to_datetime(df["win_start"], unit="s", utc=True)
    df["week"] = df["date"].dt.isocalendar().week
    df["iso_year"] = df["date"].dt.isocalendar().year
    # side pick: bet Up if proba_up_cal >= threshold, else bet Down
    df["side_up"] = (df["proba_up_cal"] >= threshold).astype(int)
    df["p_side_cal"] = np.where(df["side_up"] == 1, df["proba_up_cal"], 1 - df["proba_up_cal"])
    df["won_side"] = ((df["side_up"] == 1) == (df["outcome_up"] == 1))
    rows = []
    for (yr, wk), g in df.groupby(["iso_year", "week"]):
        if len(g) < 5:
            continue
        auc = roc_auc_score(g["outcome_up"], g["proba_up_raw"]) if len(np.unique(g["outcome_up"])) > 1 else 0.5
        rows.append({
            "week": f"{yr}-W{wk:02d}",
            "n": len(g),
            "auc": round(auc, 4),
            "cal_acc": round((g["proba_up_cal"] >= 0.5).eq(g["outcome_up"]).mean(), 4),
            "p_side_mean": round(g["p_side_cal"].mean(), 4),
            "wr_side": round(g["won_side"].mean(), 4),
            "n_side": int(g["won_side"].sum()),
        })
    return rows


def main():
    df = pd.read_parquet(IN_PATH).sort_values("win_start").reset_index(drop=True)
    df["date"] = pd.to_datetime(df["win_start"], unit="s", utc=True).dt.date
    dates = sorted(df["date"].unique())
    print(f"Dataset: {len(df):,} rows, {dates[0]} → {dates[-1]} ({len(dates)} days)")

    TR, VAL, TE = 15, 2, 3

    all_proba_raw = np.full(len(df), np.nan)
    all_proba_cal = np.full(len(df), np.nan)
    fold_stats = []

    i = 0
    fold = 0
    while i + TR + VAL + TE <= len(dates):
        tr_days = dates[i:i + TR]
        val_days = dates[i + TR:i + TR + VAL]
        te_days = dates[i + TR + VAL:i + TR + VAL + TE]

        tr = df[df["date"].isin(tr_days)]
        val = df[df["date"].isin(val_days)]
        te = df[df["date"].isin(te_days)]

        Xt = tr[FEATURES].fillna(0).values
        yt = tr["outcome_up"].values
        Xv = val[FEATURES].fillna(0).values
        yv = val["outcome_up"].values
        Xe = te[FEATURES].fillna(0).values
        ye = te["outcome_up"].values

        model, iso = train_and_calibrate(Xt, yt, Xv, yv)
        raw = model.predict_proba(Xe)[:, 1]
        cal = iso.transform(raw)
        all_proba_raw[te.index] = raw
        all_proba_cal[te.index] = cal

        auc = roc_auc_score(ye, raw) if len(np.unique(ye)) > 1 else 0.5
        brier_raw = brier_score_loss(ye, raw)
        brier_cal = brier_score_loss(ye, cal)
        # calibrated accuracy at 0.5
        cal_acc = ((cal >= 0.5) == ye).mean()
        print(f"  fold {fold:2d} [{te_days[0]}..{te_days[-1]}] n={len(te):5d} "
              f"AUC={auc:.4f} brier_raw={brier_raw:.4f} brier_cal={brier_cal:.4f} cal_acc={cal_acc:.4f}")
        fold_stats.append({"fold": fold, "start": str(te_days[0]), "end": str(te_days[-1]),
                          "n": len(te), "auc": round(auc, 4),
                          "brier_raw": round(brier_raw, 4), "brier_cal": round(brier_cal, 4),
                          "cal_acc": round(float(cal_acc), 4)})
        fold += 1
        i += TE

    mask = ~np.isnan(all_proba_cal)
    pred_df = df[mask].copy()
    pred_df["proba_up_raw"] = all_proba_raw[mask]
    pred_df["proba_up_cal"] = all_proba_cal[mask]
    pred_df.to_parquet(PRED_OUT, index=False)
    print(f"\nOOS predictions: {mask.sum():,} windows → {PRED_OUT}")

    # overall OOS metrics
    y = pred_df["outcome_up"].values
    pr = pred_df["proba_up_raw"].values
    pc = pred_df["proba_up_cal"].values
    o_auc = roc_auc_score(y, pr)
    o_brier = brier_score_loss(y, pc)
    o_cal_acc = ((pc >= 0.5) == y).mean()
    print(f"\nOverall OOS: AUC={o_auc:.4f} Brier={o_brier:.4f} cal_acc={o_cal_acc:.4f}")

    # high-confidence side stats at p >= 0.6
    side_up = (pc >= 0.6).astype(int)
    p_side = np.where(side_up == 1, pc, 1 - pc)
    won = ((side_up == 1) == (y == 1))
    n_side = side_up.sum()
    wr = won.mean() if n_side else 0
    print(f"High-conf side (p>=0.6): n={n_side} ({n_side/len(y)*100:.1f}%) WR={wr:.4f} "
          f"mean p_side={p_side.mean():.4f}")

    # weekly stability
    wk = weekly_stats(pred_df)
    print("\nPer-week stability:")
    print(f"  {'week':<10} {'n':>6} {'AUC':>6} {'cal_acc':>8} {'p_side':>7} {'WR':>6}")
    for r in wk:
        print(f"  {r['week']:<10} {r['n']:>6d} {r['auc']:>6.4f} {r['cal_acc']:>8.4f} "
              f"{r['p_side_mean']:>7.4f} {r['wr_side']:>6.4f}")

    # final full-data model
    print("\nTraining final full-data model...")
    X = df[FEATURES].fillna(0).values
    y = df["outcome_up"].values
    split = int(len(X) * 0.9)
    final_model, final_iso = train_and_calibrate(X[:split], y[:split], X[split:], y[split:])
    final_auc = roc_auc_score(y[split:], final_model.predict_proba(X[split:])[:, 1])
    print(f"  final model val AUC = {final_auc:.4f}")

    with open(MODEL_OUT, "wb") as f:
        pickle.dump({"model": final_model, "iso": final_iso,
                    "features": FEATURES, "fold_stats": fold_stats}, f)
    print(f"  saved → {MODEL_OUT}")

    stats = {"fold_stats": fold_stats, "weekly": wk,
             "overall": {"auc": round(float(o_auc), 4), "brier": round(float(o_brier), 4),
                         "cal_acc": round(float(o_cal_acc), 4),
                         "high_conf_n": int(n_side), "high_conf_wr": round(float(wr), 4)}}
    with open(STATS_OUT, "w") as f:
        json.dump(stats, f, indent=2)
    print(f"  stats → {STATS_OUT}")

    imp = pd.DataFrame({"feat": FEATURES,
                        "imp": final_model.booster_.feature_importance(importance_type="gain")})
    imp = imp.sort_values("imp", ascending=False)
    print("\nTop 15 features:")
    for _, row in imp.head(15).iterrows():
        print(f"  {row['feat']:<25} {row['imp']:>10,.0f}")


if __name__ == "__main__":
    main()
