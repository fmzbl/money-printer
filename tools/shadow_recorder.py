"""Read-only shadow recorder for the v3 model on Polymarket BTC 5-min windows.

For every window, shortly after t+120s it:
- rebuilds the v3 features exactly as training did (models/source/features_v3.py,
  same Binance 1m bars and CLOB /prices-history inputs), and scores the bound
  model_v3.pkl (SHA-256 checked at start);
- snapshots the real order book of both tokens (best ask, depth, top levels);
- records two decisions: the backtest rule priced off the stale history price
  (up_at_120 + 0.02), and the same rule priced off the real best ask;
- later records Polymarket's official resolution (Chainlink-settled, read from
  Gamma outcomePrices) plus the Binance close>open label used in training.

Only public, unauthenticated GET endpoints are used. There is no wallet, key or
order path. Output is append-only JSONL; tools/shadow_report.py scores it.

Run with the pm-lab virtualenv (lightgbm, scikit-learn, pandas):
    /home/facu/code/pm-lab/.venv/bin/python tools/shadow_recorder.py
"""
import argparse, fcntl, hashlib, json, os, pickle, sys, time, traceback
import urllib.parse, urllib.request
from datetime import datetime, timezone

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "models", "source"))
from features_v3 import build_features  # noqa: E402

MODEL_PATH = os.path.join(ROOT, "models", "source", "model_v3.pkl")
MODEL_SHA256 = "2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d"
GAMMA = "https://gamma-api.polymarket.com"
CLOB = "https://clob.polymarket.com"
BINANCE = "https://api.binance.com/api/v3/klines"

WIN = 300
ENTRY_TIME = 120
DECIDE_AT = 122           # seconds after window start: 1m bar [60,120) is closed
CONTEXT_WINDOWS = 72      # 6h of prior windows (vol_6h needs 60, BB 20, regime 30)
RESOLVE_GIVE_UP = 6 * 3600

# Backtest rule (models/source/backtest_fees_v3.py, champion config)
MIN_EDGE, MIN_FILL, MAX_FILL, SLIP = 0.15, 0.18, 0.75, 0.02
STAKE_USD = 20.0          # notional used to walk the book for a realistic fill
BOOK_LEVELS = 15


def now():
    return time.time()


def log(msg):
    print(f"[{datetime.now(timezone.utc):%Y-%m-%d %H:%M:%S}] {msg}", flush=True)


def get(url, **params):
    q = urllib.parse.urlencode(params)
    req = urllib.request.Request(f"{url}?{q}", headers={"User-Agent": "money-printer-shadow/0.1"})
    last = None
    for attempt in range(3):
        try:
            with urllib.request.urlopen(req, timeout=8) as r:
                return json.loads(r.read())
        except Exception as e:  # noqa: BLE001 - retried, then surfaced
            last = e
            time.sleep(0.5 * (attempt + 1))
    raise last


def append(path, rec):
    with open(path, "a") as f:
        f.write(json.dumps(rec, separators=(",", ":")) + "\n")
        f.flush()
        os.fsync(f.fileno())


def load_model():
    with open(MODEL_PATH, "rb") as f:
        blob = f.read()
    digest = hashlib.sha256(blob).hexdigest()
    if digest != MODEL_SHA256:
        raise SystemExit(f"model hash mismatch: {digest}")
    state = pickle.loads(blob)
    return state["model"], state["iso"], state["features"]


def klines(interval, start_ts, limit):
    rows = get(BINANCE, symbol="BTCUSDT", interval=interval, startTime=start_ts * 1000, limit=limit)
    return {int(r[0]) // 1000: r for r in rows}


def bar(r):
    return {"t": int(r[0]) // 1000, "open": float(r[1]), "high": float(r[2]),
            "low": float(r[3]), "close": float(r[4]), "vol": float(r[5])}


def context_rows(ws):
    """Prior windows as training saw them: first two 1m bars + Binance close>open label."""
    start = ws - CONTEXT_WINDOWS * WIN
    k1 = klines("1m", start, CONTEXT_WINDOWS * 5)
    k5 = klines("5m", start, CONTEXT_WINDOWS)
    rows = []
    for w in range(start, ws, WIN):
        if w not in k5 or w not in k1 or w + 60 not in k1:
            continue
        o, c = float(k5[w][1]), float(k5[w][4])
        rows.append({"win_start": w, "btc_open": o, "btc_close": c,
                     "outcome": "Up" if c > o else "Down",
                     "m1": [bar(k1[w]), bar(k1[w + 60])], "up_hist": [], "down_hist": []})
    return rows


def fetch_market(ws):
    slug = f"btc-updown-5m-{ws}"
    data = get(f"{GAMMA}/events", slug=slug)
    if not data or data[0].get("slug") != slug:
        return None
    for m in data[0].get("markets", []):
        outcomes = json.loads(m.get("outcomes", "[]"))
        tokens = json.loads(m.get("clobTokenIds", "[]"))
        if "Up" in outcomes and "Down" in outcomes:
            return {"slug": slug, "tokens": dict(zip(outcomes, tokens)), "raw": m}
    return None


def price_history(token, ws, end_ts):
    h = get(f"{CLOB}/prices-history", market=token, startTs=ws - 5, endTs=end_ts, fidelity=1)
    return [[int(p["t"]), float(p["p"])] for p in h.get("history", [])]


def book(token):
    b = get(f"{CLOB}/book", token_id=token)
    asks = sorted(((float(a["price"]), float(a["size"])) for a in b.get("asks", [])))
    bids = sorted(((float(a["price"]), float(a["size"])) for a in b.get("bids", [])), reverse=True)
    return {"asks": asks[:BOOK_LEVELS], "bids": bids[:BOOK_LEVELS],
            "book_ts": b.get("timestamp"), "min_order_size": b.get("min_order_size"),
            "tick_size": b.get("tick_size"), "last_trade_price": b.get("last_trade_price")}


def walk_asks(asks, usd):
    """Buy up to `usd` notional by walking the asks; returns (shares, spent, vwap)."""
    shares = spent = 0.0
    for price, size in asks:
        take = min(size, (usd - spent) / price)
        if take <= 0:
            break
        shares += take
        spent += take * price
        if spent >= usd - 1e-9:
            break
    return shares, spent, (spent / shares if shares else None)


def rule(p, up_fill, dn_fill):
    """backtest_fees_v3.run() selection: EV side, edge, agreement and fill band."""
    if not (up_fill and dn_fill and 0 < up_fill < 1 and 0 < dn_fill < 1):
        return None
    ev_up, ev_dn = p / up_fill - 1.0, (1 - p) / dn_fill - 1.0
    side, fill, prob, ev = (("Up", up_fill, p, ev_up) if ev_up >= ev_dn
                            else ("Down", dn_fill, 1 - p, ev_dn))
    ok = ev >= MIN_EDGE and prob >= 0.5 and MIN_FILL <= fill <= MAX_FILL
    return {"bet": ok, "side": side, "fill": round(fill, 4), "prob": prob, "ev": ev}


def decide(ws, model, iso, features):
    t0 = now()
    rec = {"kind": "decision", "win_start": ws, "slug": f"btc-updown-5m-{ws}"}
    k1 = klines("1m", ws, 2)
    if ws not in k1 or ws + 60 not in k1:
        rec["skip"] = "missing_1m_bars"
        return rec
    market = fetch_market(ws)
    if market is None:
        rec["skip"] = "no_market"
        return rec
    m = market["raw"]
    rec["market"] = {k: m.get(k) for k in ("acceptingOrders", "liquidityNum", "feeSchedule",
                                            "feeType", "feesEnabled", "orderMinSize",
                                            "resolutionSource")}
    tok = market["tokens"]
    t_hist = int(now())
    up_hist = price_history(tok["Up"], ws, t_hist)
    dn_hist = price_history(tok["Down"], ws, t_hist)
    books = {"Up": book(tok["Up"]), "Down": book(tok["Down"])}
    t_book = now()

    row = {"win_start": ws, "outcome": None, "m1": [bar(k1[ws]), bar(k1[ws + 60])],
           "up_hist": up_hist, "down_hist": dn_hist}
    feats = [f for f in build_features(context_rows(ws) + [row]) if f["win_start"] == ws]
    rec.update(up_hist=up_hist, down_hist=dn_hist, books=books,
               t_hist=t_hist, t_book=round(t_book, 3), t_book_rel=round(t_book - ws, 1))
    if not feats:
        rec["skip"] = "no_features"  # history had no price at or before t+120
        return rec
    f = feats[0]
    x = np.array([[0.0 if f.get(k) is None else f.get(k) for k in features]], dtype=float)
    x = np.nan_to_num(x)
    raw = float(model.predict_proba(x)[0][1])
    cal = float(iso.transform([raw])[0])
    rec.update(p_raw=raw, p_cal=cal, features={k: f.get(k) for k in features})

    # 1) what the backtest would do: stale history price + fixed slippage
    stale = rule(cal, min(0.99, f["up_at_120"] + SLIP), min(0.99, f["dn_at_120"] + SLIP))
    # 2) same rule against the real book
    best = {s: (books[s]["asks"][0][0] if books[s]["asks"] else None) for s in ("Up", "Down")}
    live = rule(cal, best["Up"], best["Down"])
    if live:
        asks = books[live["side"]]["asks"]
        shares, spent, vwap = walk_asks(asks, STAKE_USD)
        live.update(best_ask_size=asks[0][1] if asks else 0.0, stake_shares=shares,
                    stake_spent=spent, stake_vwap=vwap)
    rec.update(stale=stale, live=live, best_ask=best, decided_in_s=round(now() - t0, 2))
    return rec


def resolve(ws):
    """Official Polymarket result once the market closes; None while pending."""
    market = fetch_market(ws)
    if market is None:
        return None
    m = market["raw"]
    prices = json.loads(m.get("outcomePrices") or "[]")
    outcomes = json.loads(m.get("outcomes", "[]"))
    if not m.get("closed") or len(prices) != 2:
        return None
    p = dict(zip(outcomes, (float(x) for x in prices)))
    if p.get("Up") == 1.0:
        return "Up"
    if p.get("Down") == 1.0:
        return "Down"
    return None


def binance_label(ws):
    k = klines("5m", ws, 1).get(ws)
    if not k:
        return None
    return "Up" if float(k[4]) > float(k[1]) else "Down"


def pending_from(path):
    decided, resolved = set(), set()
    if os.path.exists(path):
        with open(path) as fh:
            for line in fh:
                r = json.loads(line)
                if r["kind"] == "decision" and "p_cal" in r:
                    decided.add(r["win_start"])
                elif r["kind"] == "resolution":
                    resolved.add(r["win_start"])
    return sorted(decided - resolved), decided | resolved


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(ROOT, "shadow", "ledger.jsonl"))
    ap.add_argument("--once", action="store_true", help="record the next window, then exit")
    args = ap.parse_args()
    os.makedirs(os.path.dirname(args.out), exist_ok=True)
    lock = open(args.out + ".lock", "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        raise SystemExit("another shadow recorder holds the lock")

    model, iso, features = load_model()
    pending, seen = pending_from(args.out)
    log(f"model ok ({len(features)} features); ledger {args.out}; {len(pending)} pending resolutions")
    append(args.out, {"kind": "start", "ts": int(now()), "model_sha256": MODEL_SHA256,
                      "rule": {"min_edge": MIN_EDGE, "min_fill": MIN_FILL, "max_fill": MAX_FILL,
                               "slip": SLIP, "stake_usd": STAKE_USD}})

    while True:
        ws = int(now()) // WIN * WIN
        if now() > ws + DECIDE_AT + 20 or ws in seen:
            ws += WIN
        wait = ws + DECIDE_AT - now()
        if wait > 0:
            time.sleep(wait)
        try:
            rec = decide(ws, model, iso, features)
        except Exception as e:  # noqa: BLE001 - keep recording the next window
            rec = {"kind": "decision", "win_start": ws, "skip": "error",
                   "error": f"{type(e).__name__}: {e}", "trace": traceback.format_exc(limit=3)}
        rec["ts"] = round(now(), 3)
        append(args.out, rec)
        seen.add(ws)
        if "p_cal" in rec:
            pending.append(ws)
            lv, st = rec.get("live") or {}, rec.get("stale") or {}
            log(f"{ws} p={rec['p_cal']:.3f} ask U/D={rec['best_ask']['Up']}/{rec['best_ask']['Down']} "
                f"stale_bet={st.get('bet')} live_bet={lv.get('bet')} {lv.get('side', '')}@{lv.get('fill', '')}")
        else:
            log(f"{ws} skip {rec.get('skip')} {rec.get('error', '')}")

        for w in list(pending):
            if now() < w + WIN + 30:
                continue
            try:
                official = resolve(w)
                if official is None and now() < w + RESOLVE_GIVE_UP:
                    continue
                append(args.out, {"kind": "resolution", "win_start": w, "official": official,
                                  "binance": binance_label(w), "ts": int(now())})
                pending.remove(w)
            except Exception as e:  # noqa: BLE001 - retried on the next loop
                log(f"resolve {w} failed: {e}")
        if args.once:
            while ws in pending:
                time.sleep(30)
                if now() < ws + WIN + 30:
                    continue
                official = resolve(ws)
                if official is None and now() < ws + RESOLVE_GIVE_UP:
                    continue
                append(args.out, {"kind": "resolution", "win_start": ws, "official": official,
                                  "binance": binance_label(ws), "ts": int(now())})
                pending.remove(ws)
            break


if __name__ == "__main__":
    main()
