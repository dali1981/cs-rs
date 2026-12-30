# %% [markdown]
# # Pre-Earnings IV Ramp Research (QuantConnect `QuantBook`)
#
# Standalone Stage 1 research script for **QuantConnect Cloud Research** (`research.ipynb`).
# Checks pre-earnings (`7 -> 2` trading days) mark integrity, real OPRA NBBO bid-ask spreads,
# combo fill-fraction economics, and `ΔIV` vs. `Δ(σ√T)` using native QuantConnect data only.

# %%
import bisect
from datetime import date, datetime, timedelta

import matplotlib.pyplot as plt
import matplotlib.ticker as mtick
import numpy as np
import pandas as pd
from AlgorithmImports import *  # noqa: F403

# --- Config ---------------------------------------------------------------
START_DATE = datetime(2025, 1, 1)
END_DATE = datetime(2025, 12, 31)
ENTRY_DAYS_BEFORE = 7  # use 5 with EXIT_DAYS_BEFORE=1 to match EODHD's 7-cal-day horizon
EXIT_DAYS_BEFORE = 2
ENTRY_TIME = (10, 0)   # ET (QuantBook uses exchange-local tz-naive datetimes)
EXIT_TIME = (15, 45)   # ET
MIN_SHORT_DTE, MAX_SHORT_DTE = 3, 45
MIN_LONG_DTE, MAX_LONG_DTE = 14, 90
MIN_EXIT_DTE = 1
WING_PCT = 0.05
MIN_MARKET_CAP = 10e9
MIN_DEBIT = 50.0
COMM_PER_LEG_SIDE = 0.65
FILL_KS = (0.0, 0.25, 0.50, 1.0)
EARNINGS_SOURCE = "auto"  # "auto" | "eodhd" | "morningstar_filedate" | "custom"
TICKERS: list[str] | None = None
MAX_EVENTS: int | None = 50  # smoke test first; set None for full year

DEFAULT_LARGECAPS = [
    "AAPL", "MSFT", "NVDA", "AMZN", "META", "GOOGL", "AVGO", "TSLA", "JPM", "LLY",
    "V", "MA", "UNH", "HD", "COST", "NFLX", "AMD", "CRM", "ORCL", "JNJ",
]
CUSTOM_EVENTS: list[tuple[str, str]] = []  # e.g. [("AAPL", "2025-01-30"), ("MSFT", "2025-01-29")]

qb = QuantBook()
spy = qb.add_equity("SPY", Resolution.DAILY).symbol
spy_hist = qb.history(spy, START_DATE - timedelta(days=30), END_DATE + timedelta(days=30), Resolution.DAILY)
trading_days = sorted({pd.Timestamp(ts).date() for ts in spy_hist.index.get_level_values(-1)})
print(f"Loaded {len(trading_days)} NYSE trading days ({trading_days[0]} to {trading_days[-1]})")

# %%
# --- 1. Earnings Events ---------------------------------------------------
def _extract_filedates(raw) -> list[date]:
    """Extract dates from QuantConnect EarningReportsFileDate (3M/6M/9M/12M) or plain datetime."""
    if raw is None:
        return []
    out: list[date] = []
    if any(hasattr(raw, attr) for attr in ("three_months", "six_months", "nine_months", "twelve_months")):
        for attr in ("three_months", "six_months", "nine_months", "twelve_months"):
            val = getattr(raw, attr, None)
            if val is not None:
                d = pd.Timestamp(val).date()
                if d.year > 1900:
                    out.append(d)
        return out
    d = pd.Timestamp(raw).date()
    return [d] if d.year > 1900 else []


def load_events(source: str = EARNINGS_SOURCE) -> list[tuple[str, date]]:
    if source == "auto":
        try:
            evs = load_events("eodhd")
            if evs:
                return evs
            print("NOTE: EODHDUpcomingEarnings returned 0 events; falling back to morningstar_filedate on DEFAULT_LARGECAPS.")
        except Exception as exc:
            print(f"NOTE: EODHDUpcomingEarnings unavailable ({exc}); falling back to morningstar_filedate on DEFAULT_LARGECAPS.")
        return load_events("morningstar_filedate")

    if source == "custom":
        evs = [(t.upper(), pd.Timestamp(d).date()) for t, d in CUSTOM_EVENTS]
        return sorted(set(evs), key=lambda x: (x[1], x[0]))[:MAX_EVENTS]

    if source == "eodhd":
        allowed = {t.upper() for t in TICKERS} if TICKERS else None
        uni = qb.add_universe(
            EODHDUpcomingEarnings,
            lambda items: [x.symbol for x in items if allowed is None or x.symbol.value.upper() in allowed],
        )
        uh = qb.universe_history(uni, START_DATE, END_DATE + timedelta(days=1))
        seen: set[tuple[str, date]] = set()
        for batch in (uh.values() if isinstance(uh, dict) else uh):
            for item in batch:
                tk = item.symbol.value.upper()
                rd = item.report_date.date()
                if START_DATE.date() <= rd <= END_DATE.date() and (allowed is None or tk in allowed):
                    seen.add((tk, rd))
        evs = sorted(seen, key=lambda x: (x[1], x[0]))
        if TICKERS is None and evs:
            eq_syms = [qb.add_equity(t, Resolution.DAILY).symbol for t in sorted({t for t, _ in evs})]
            mcap = qb.get_fundamental(eq_syms, "MarketCap", START_DATE, END_DATE)
            col_map = {c.value.upper() if hasattr(c, "value") else str(c).upper(): c for c in mcap.columns}
            kept = []
            for tk, rd in evs:
                col = col_map.get(tk)
                if col is None:
                    continue
                s = mcap[col].dropna()
                s = s[s.index <= pd.Timestamp(rd)]
                if not s.empty and float(s.iloc[-1]) >= MIN_MARKET_CAP:
                    kept.append((tk, rd))
            evs = kept
        return evs[:MAX_EVENTS]

    if source == "morningstar_filedate":
        print("NOTE: Morningstar EarningReports.FileDate is the 10-Q/10-K filing date, not guaranteed press-release date.")
        pool = [t.upper() for t in (TICKERS or DEFAULT_LARGECAPS)]
        eq_syms = [qb.add_equity(t, Resolution.DAILY).symbol for t in pool]
        fd = qb.get_fundamental(eq_syms, "EarningReports.FileDate", START_DATE, END_DATE)
        seen: set[tuple[str, date]] = set()
        for col in fd.columns:
            tk = col.value.upper() if hasattr(col, "value") else str(col).upper()
            for raw in fd[col].dropna().tolist():
                for d in _extract_filedates(raw):
                    if START_DATE.date() <= d <= END_DATE.date():
                        seen.add((tk, d))
        return sorted(seen, key=lambda x: (x[1], x[0]))[:MAX_EVENTS]

    raise ValueError(f"Unknown EARNINGS_SOURCE: {source}")


events = load_events()
print(f"Loaded {len(events)} events (source={EARNINGS_SOURCE}, MAX_EVENTS={MAX_EVENTS})")

# %%
# --- 2. Fetch OPRA Quotes & Native OptionUniverse IV ----------------------
def shift_trading_day(anchor: date, offset: int):
    idx = bisect.bisect_left(trading_days, anchor)
    target = idx + offset
    return trading_days[target] if 0 <= target < len(trading_days) else None


def latest_close(sym, dt: datetime, mode) -> float | None:
    df = qb.history(TradeBar, sym, dt - timedelta(minutes=15), dt, Resolution.MINUTE, data_normalization_mode=mode)
    if df is None or df.empty or "close" not in df.columns:
        return None
    s = df["close"].dropna()
    return float(s.iloc[-1]) if not s.empty else None


def fetch_quotes(leg_syms: list, dt: datetime) -> dict:
    # Verified live QC QuoteBar index: ['expiry', 'strike', 'type', 'symbol', 'time']
    df = qb.history(QuoteBar, leg_syms, dt - timedelta(minutes=15), dt, Resolution.MINUTE)
    out = {}
    if df is None or df.empty:
        return out
    sym_map = {s.value: s for s in leg_syms}
    for idx, row in df.iterrows():
        parts = idx if isinstance(idx, tuple) else (idx,)
        bar_dt = pd.Timestamp(parts[-1]).to_pydatetime()
        if bar_dt > dt:
            continue
        sym_val = next(
            (p.value if hasattr(p, "value") else str(p) for p in parts[:-1] if (p.value if hasattr(p, "value") else str(p)) in sym_map),
            None,
        )
        if sym_val is None:
            continue
        bid, ask = float(row.get("bidclose", np.nan)), float(row.get("askclose", np.nan))
        if sym_val not in out or bar_dt >= out[sym_val][0]:
            valid = np.isfinite(bid) and np.isfinite(ask) and bid > 0 and ask > bid
            out[sym_val] = (bar_dt, bid, ask, valid)
    return out


def fetch_iv_map(canon_sym, d0: date, d1: date) -> dict:
    iv_map = {}
    hist = qb.history[OptionUniverse](
        canon_sym,
        datetime(d0.year, d0.month, d0.day),
        datetime(d1.year, d1.month, d1.day) + timedelta(days=1),
    )
    for chain in hist:
        day = chain.end_time.date() if hasattr(chain, "end_time") else None
        raw_items = chain.data if hasattr(chain, "data") else chain
        items = raw_items.values() if isinstance(raw_items, dict) else raw_items
        for c in items:
            c_day = day or (c.end_time.date() if hasattr(c, "end_time") else None)
            iv = float(c.implied_volatility) if c.implied_volatility is not None else np.nan
            if c_day is not None and np.isfinite(iv) and iv > 0:
                iv_map[(c.symbol.value, c_day)] = iv
    return iv_map


eq_cache, opt_canon_cache, sub_opts = {}, {}, set()
rows = []

for tk, ed in events:
    entry_d = shift_trading_day(ed, -ENTRY_DAYS_BEFORE)
    exit_d = shift_trading_day(ed, -EXIT_DAYS_BEFORE)
    if entry_d is None or exit_d is None or entry_d >= exit_d:
        continue
    entry_dt = datetime(entry_d.year, entry_d.month, entry_d.day, *ENTRY_TIME)
    exit_dt = datetime(exit_d.year, exit_d.month, exit_d.day, *EXIT_TIME)

    if tk not in eq_cache:
        eq = qb.add_equity(tk, Resolution.MINUTE, data_normalization_mode=DataNormalizationMode.RAW)
        eq.set_data_normalization_mode(DataNormalizationMode.RAW)
        eq_cache[tk] = eq.symbol
        opt_canon_cache[tk] = qb.add_option(tk, Resolution.MINUTE).symbol
    eq_sym = eq_cache[tk]

    raw_e, adj_e = latest_close(eq_sym, entry_dt, DataNormalizationMode.RAW), latest_close(eq_sym, entry_dt, DataNormalizationMode.ADJUSTED)
    raw_x, adj_x = latest_close(eq_sym, exit_dt, DataNormalizationMode.RAW), latest_close(eq_sym, exit_dt, DataNormalizationMode.ADJUSTED)
    if None in (raw_e, adj_e, raw_x, adj_x) or min(raw_e, adj_e, raw_x, adj_x) <= 0:
        continue
    corp_action = abs((raw_x / raw_e - 1.0) - (adj_x / adj_e - 1.0)) > 0.02

    chain = list(qb.option_chain_provider.get_option_contract_list(eq_sym, entry_dt))
    by_exp: dict = {}
    for s in chain:
        exp = s.id.date.date()
        right = "C" if s.id.option_right == OptionRight.CALL else "P"
        by_exp.setdefault(exp, {"C": {}, "P": {}})[right][float(s.id.strike_price)] = s
    exps = sorted(by_exp)
    front_exp = next((e for e in exps if e > ed and MIN_SHORT_DTE <= (e - entry_d).days <= MAX_SHORT_DTE and (e - exit_d).days >= MIN_EXIT_DTE), None)
    if front_exp is None:
        continue
    back_exp = next((e for e in exps if e > front_exp and MIN_LONG_DTE <= (e - entry_d).days <= MAX_LONG_DTE), None)

    fc, fp = by_exp[front_exp]["C"], by_exp[front_exp]["P"]
    vehicles: dict[str, list[tuple[object, int]]] = {}
    fb = sorted(set(fc) & set(fp))
    if fb:
        k_atm = min(fb, key=lambda k: abs(k - raw_e))
        vehicles["straddle-long"] = [(fc[k_atm], 1), (fp[k_atm], 1)]
    if fp and fc:
        kp = min(fp, key=lambda k: abs(k - raw_e * (1 - WING_PCT)))
        kc = min(fc, key=lambda k: abs(k - raw_e * (1 + WING_PCT)))
        if kp < kc:
            vehicles["strangle-long"] = [(fp[kp], 1), (fc[kc], 1)]
    if back_exp is not None:
        bc, bp = by_exp[back_exp]["C"], by_exp[back_exp]["P"]
        if (sc := sorted(set(fc) & set(bc))):
            k_c = min(sc, key=lambda k: abs(k - raw_e))
            vehicles["calendar-call"] = [(fc[k_c], -1), (bc[k_c], 1)]
        if (sp := sorted(set(fp) & set(bp))):
            k_p = min(sp, key=lambda k: abs(k - raw_e))
            vehicles["calendar-put"] = [(fp[k_p], -1), (bp[k_p], 1)]
        if (sb := sorted(set(fc) & set(bc) & set(fp) & set(bp))):
            k_b = min(sb, key=lambda k: abs(k - raw_e))
            vehicles["calendar-straddle"] = [(fc[k_b], -1), (fp[k_b], -1), (bc[k_b], 1), (bp[k_b], 1)]
    if not vehicles:
        continue

    uniq_syms = list({s.value: s for legs in vehicles.values() for s, _ in legs}.values())
    for s in uniq_syms:
        if s.value not in sub_opts:
            qb.add_option_contract(s, Resolution.MINUTE)
            sub_opts.add(s.value)

    q_e, q_x = fetch_quotes(uniq_syms, entry_dt), fetch_quotes(uniq_syms, exit_dt)
    iv_map = fetch_iv_map(opt_canon_cache[tk], entry_d, exit_d)
    t_e = (front_exp - entry_d).days / 365.0
    t_x = (front_exp - exit_d).days / 365.0

    for vid, legs in vehicles.items():
        valid = all(s.value in q_e and q_e[s.value][3] and s.value in q_x and q_x[s.value][3] for s, _ in legs)
        rec = {
            "symbol": tk, "earnings_date": str(ed), "quarter": f"{ed.year}Q{(ed.month - 1) // 3 + 1}",
            "entry_date": str(entry_d), "exit_date": str(exit_d), "vehicle": vid,
            "n_legs": len(legs), "corp_action": corp_action, "valid_quote": valid,
        }
        if not valid:
            rows.append(rec)
            continue

        entry_mid = 100.0 * sum(side * 0.5 * (q_e[s.value][1] + q_e[s.value][2]) for s, side in legs)
        exit_mid = 100.0 * sum(side * 0.5 * (q_x[s.value][1] + q_x[s.value][2]) for s, side in legs)
        gross_pnl = exit_mid - entry_mid
        hs_e = [0.5 * (q_e[s.value][2] - q_e[s.value][1]) for s, _ in legs]
        hs_x = [0.5 * (q_x[s.value][2] - q_x[s.value][1]) for s, _ in legs]
        mids_e = [0.5 * (q_e[s.value][1] + q_e[s.value][2]) for s, _ in legs]
        combo_spd_e = 200.0 * sum(hs_e)
        combo_hs_rt = 100.0 * (sum(hs_e) + sum(hs_x))
        comm_rt = 2.0 * len(legs) * COMM_PER_LEG_SIDE

        f_e_vals = [iv_map.get((s.value, entry_d), np.nan) for s, _ in legs if s.id.date.date() == front_exp]
        f_x_vals = [iv_map.get((s.value, exit_d), np.nan) for s, _ in legs if s.id.date.date() == front_exp]
        f_iv_e = float(np.nanmean(f_e_vals)) if any(np.isfinite(f_e_vals)) else np.nan
        f_iv_x = float(np.nanmean(f_x_vals)) if any(np.isfinite(f_x_vals)) else np.nan
        rec.update({
            "debit": entry_mid,
            "gross_pnl": gross_pnl,
            "gross_ret": gross_pnl / entry_mid if entry_mid > 0 else np.nan,
            "combo_spd_e": combo_spd_e,
            "combo_spd_pct": combo_spd_e / entry_mid if entry_mid > 0 else np.nan,
            "combo_hs_rt": combo_hs_rt,
            "leg_hs_cents": float(np.mean(hs_e) * 100.0),
            "leg_hs_pct": float(np.mean([h / m for h, m in zip(hs_e, mids_e) if m > 0])),
            "comm_rt": comm_rt,
            "delta_iv": f_iv_x - f_iv_e,
            "delta_imp_move": (f_iv_x * np.sqrt(t_x) - f_iv_e * np.sqrt(t_e)) if (t_e > 0 and t_x > 0) else np.nan,
        })
        for k in FILL_KS:
            pnl_k = gross_pnl - k * combo_hs_rt - comm_rt
            rec[f"pnl_k{int(k * 100):03d}"] = pnl_k
            rec[f"ret_k{int(k * 100):03d}"] = pnl_k / entry_mid if entry_mid > 0 else np.nan
        rows.append(rec)

raw_df = pd.DataFrame(rows)
if raw_df.empty:
    clean_df = pd.DataFrame()
    print("Funnel: raw=0 (no trade rows collected — check events/quotes).")
else:
    clean_df = raw_df[
        raw_df["valid_quote"].fillna(False)
        & ~raw_df["corp_action"].fillna(True)
        & (raw_df["debit"].fillna(-1) >= MIN_DEBIT)
    ].copy()
    print(f"Funnel: raw={len(raw_df)} -> valid_nbbo={int(raw_df['valid_quote'].sum())} -> clean={len(clean_df)}")

# %%
# --- 3. Mechanism, Spread Anatomy, Fill Ladder & Go/No-Go Gates -----------
def clustered_t(rets, e_dates, x_dates) -> float:
    r = np.asarray(rets, dtype=float)
    ok = np.isfinite(r)
    if ok.sum() < 2:
        return np.nan
    r = r[ok]
    s = np.array([pd.Timestamp(d).toordinal() for d, v in zip(e_dates, ok) if v])
    e = np.array([pd.Timestamp(d).toordinal() for d, v in zip(x_dates, ok) if v])
    err = r - r.mean()
    ov = (s[:, None] <= e[None, :]) & (s[None, :] <= e[:, None])
    s_val = float(np.sum(np.outer(err, err) * ov))
    return float(r.mean() / np.sqrt((len(r) / (len(r) - 1)) * s_val / len(r) ** 2)) if s_val > 0 else np.nan


if clean_df.empty:
    print("No clean trades to summarize.")
else:
    ev_mech = clean_df[clean_df["vehicle"] == "straddle-long"].dropna(subset=["delta_iv", "delta_imp_move"]).drop_duplicates(["symbol", "earnings_date"])
    if not ev_mech.empty:
        print("\n=== Mechanism (straddle-long front ATM) ===")
        for col, lbl in [("delta_iv", "Raw ΔIV (vp)"), ("delta_imp_move", "Remaining Δ(σ√T) (% spot)")]:
            v = ev_mech[col].to_numpy(dtype=float) * 100.0
            print(f"{lbl:26s} n={len(v):4d}  >0={np.mean(v > 0)*100:5.1f}%  mean={v.mean():+6.2f}  med={np.median(v):+6.2f}")

    summary_rows, spread_rows, gate_rows = [], [], []
    for vid in ("straddle-long", "strangle-long", "calendar-call", "calendar-put", "calendar-straddle"):
        sub = clean_df[clean_df["vehicle"] == vid]
        if sub.empty:
            continue
        spread_rows.append({
            "vehicle": vid, "n": len(sub),
            "leg_hs_p50_¢": round(float(sub["leg_hs_cents"].median()), 2),
            "leg_hs_p90_¢": round(float(sub["leg_hs_cents"].quantile(0.9)), 2),
            "leg_hs_p50_%": round(float(sub["leg_hs_pct"].median() * 100), 2),
            "combo_p50_%deb": round(float(sub["combo_spd_pct"].median() * 100), 1),
        })
        gr, gu = sub["gross_ret"].to_numpy(float), sub["gross_pnl"].to_numpy(float)
        cap = sub["debit"].to_numpy(float)
        t_cl = clustered_t(gr, sub["entry_date"], sub["exit_date"])
        net_num = float(np.mean((gu - sub["comm_rt"].to_numpy(float)) / cap))
        be_k = net_num / float(np.mean(sub["combo_hs_rt"].to_numpy(float) / cap))
        be_cents = net_num / float(np.mean(200.0 * sub["n_legs"].to_numpy(float) / cap)) * 100.0
        rec = {
            "vehicle": vid, "n": len(sub), "win%": round(float((gr > 0).mean() * 100), 1),
            "gross%": round(float(gr.mean() * 100), 2), "gross_$": round(float(gu.mean()), 2),
            "t_cl": round(t_cl, 2), "be_k*": round(be_k, 3), "be_hs¢": round(be_cents, 2),
        }
        for k in FILL_KS:
            tag = f"k{int(k * 100):03d}"
            rec[f"k={k:.2f}%"] = round(float(sub[f"ret_{tag}"].mean() * 100), 2)
            rec[f"k={k:.2f}$"] = round(float(sub[f"pnl_{tag}"].mean()), 2)
        summary_rows.append(rec)

        g1 = gr.mean() > 0 and gu.mean() > 0 and np.isfinite(t_cl) and t_cl >= 2.0
        r25, u25 = sub["ret_k025"], sub["pnl_k025"]
        g2 = len(sub) >= 150 and r25.mean() > 0 and u25.mean() > 0
        qm = sub.groupby("quarter")["ret_k025"].mean()
        ex3 = sub.sort_values("ret_k025", ascending=False).iloc[3:]["ret_k025"].mean() if len(sub) > 3 else np.nan
        g3 = int((qm > 0).sum()) >= 3 and np.isfinite(ex3) and ex3 > 0
        gate_rows.append({
            "vehicle": vid, "G1_mid": "PASS" if g1 else "FAIL",
            "G2_k025": "PASS" if g2 else "FAIL", "pos_q": f"{int((qm > 0).sum())}/{len(qm)}",
            "ex_top3%": round(float(ex3 * 100), 2) if np.isfinite(ex3) else np.nan,
            "G3_stab": "PASS" if g3 else "FAIL",
            "verdict": "PASS -> Stage 2" if (g1 and g2 and g3) else "NO-GO",
        })

    print("\n=== OPRA NBBO Spread Anatomy ===")
    print(pd.DataFrame(spread_rows).to_string(index=False))
    sum_df = pd.DataFrame(summary_rows)
    print("\n=== Vehicle Fill-Fraction Ladder (+$0.65/leg-side) ===")
    print(sum_df.to_string(index=False))
    print("\n=== Stage 1 Go/No-Go Gates ===")
    print(pd.DataFrame(gate_rows).to_string(index=False))

    if not sum_df.empty:
        fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.5, 4.2))
        for _, row in sum_df.iterrows():
            ax1.plot(FILL_KS, [row[f"k={k:.2f}%"] for k in FILL_KS], marker="o", label=f"{row['vehicle']} (k*={row['be_k*']:.2f})")
            ax2.plot(FILL_KS, [row[f"k={k:.2f}$"] for k in FILL_KS], marker="o", label=row["vehicle"])
        for ax, fmt, yl in [(ax1, mtick.PercentFormatter(decimals=0), "Mean Return (%)"), (ax2, mtick.StrMethodFormatter("${x:,.0f}"), "Mean 1-Contract P&L ($)")]:
            ax.axhline(0.0, color="black", ls="--", lw=1.0)
            ax.yaxis.set_major_formatter(fmt)
            ax.set_xlabel("Combo Fill Fraction k (0=mid, 1=natural)")
            ax.set_ylabel(yl)
            ax.grid(alpha=0.25)
            ax.legend(fontsize=8)
        plt.tight_layout()
        plt.show()
