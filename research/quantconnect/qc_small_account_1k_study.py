"""Small-Account ($1,000) Pre-Earnings Long-Vol Viability Study (QC Cloud).

- MODE="collect": saves W10 valid rows (5 long-vol structures, 2022-2025, no upfront
  debit/spread/IV-RV cutoffs) + funnel JSON to QC ObjectStore.
- MODE="analyze": reads ObjectStore CSVs (2022-2025), runs distributions-first analysis,
  fee/spread drag, T+1 cash-account survival sim, and capital sweep; logs tables + JSON.
"""

import bisect
import io
import json
import math
import random
from datetime import date, datetime, timedelta

import numpy as np
import pandas as pd
from scipy.optimize import brentq
from scipy.stats import norm
from AlgorithmImports import *  # noqa: F403

MODE = "collect"  # "collect" | "analyze"
STUDY_YEAR = 2024
YEARS = (2022, 2023, 2024, 2025)
OS_PREFIX = "pre_earnings_1k"

ENTRY_DAYS_BEFORE = 10
ENTRY_TIME = (15, 45)
EXIT_TIME = (15, 45)
MIN_PRICE = 5.0
MIN_FRONT_MAX_DTE = 35
MIN_MONTHLY_DTE, MAX_MONTHLY_DTE = 25, 65
MIN_EXIT_DTE = 1
MAX_RANK101_300_EVENTS = 260
COMM_PER_LEG_SIDE = 0.65
COMM_ENTRY = 2 * COMM_PER_LEG_SIDE  # $1.30
COMM_EXIT = 2 * COMM_PER_LEG_SIDE   # $1.30
COMM_RT = 4 * COMM_PER_LEG_SIDE     # $2.60
FILL_KS = (0.0, 0.25, 0.50, 1.0)
RATE = 0.05

VEHICLES = (
    "straddle_monthly",
    "straddle_front",
    "strangle_5pct_monthly",
    "strangle_10pct_monthly",
    "strangle_5pct_front",
)

CSV_COLS = [
    "year", "quarter", "symbol", "ed", "rt", "entry_date", "exit_date",
    "universe_tier", "dvol_rank", "avg_dvol", "vehicle", "expiry_kind",
    "expiry_date", "dte_entry", "dte_exit", "spot_e", "spot_x", "k_put", "k_call",
    "debit", "exit_val", "max_leg_spd_pct", "combo_spd_usd", "combo_spd_pct",
    "combo_hs_e", "combo_hs_x", "combo_hs_rt", "leg_hs_e_cents", "leg_hs_x_cents",
    "iv_e", "iv_x", "rv_20d", "iv_rv_ratio", "term_ratio", "delta_iv",
    "delta_imp_move", "delta_pnl", "gamma_pnl", "theta_pnl", "vega_pnl",
    "unexp_pnl", "gross_pnl", "gross_ret",
]

DEBIT_BINS = [(0, 100), (100, 250), (250, 500), (500, 1000), (1000, 2500), (2500, 1e9)]
DEBIT_LABELS = ["$0-100", "$100-250", "$250-500", "$500-1k", "$1k-2.5k", "$2.5k+"]

DRAG_BINS = [(50, 100), (100, 200), (200, 300), (300, 500), (500, 1000), (1000, 1e9)]
DRAG_LABELS = ["$50-100", "$100-200", "$200-300", "$300-500", "$500-1k", "$1k+"]

AFFORD_THRESHOLDS = (100, 200, 250, 333, 500, 750, 1000)


def _r(val, digits=4):
    if val is None:
        return None
    try:
        fv = float(val)
    except Exception:
        return None
    if not math.isfinite(fv):
        return None
    return round(fv, digits)


def bs_price(spot: float, strike: float, t_yr: float, vol: float, rate: float, right: str) -> float:
    if spot <= 0 or strike <= 0:
        return 0.0
    if t_yr <= 0 or vol <= 0:
        return max(0.0, spot - strike) if right == "C" else max(0.0, strike - spot)
    st = math.sqrt(t_yr)
    d1 = (math.log(spot / strike) + (rate + 0.5 * vol * vol) * t_yr) / (vol * st)
    d2 = d1 - vol * st
    dk = strike * math.exp(-rate * t_yr)
    if right == "C":
        return float(spot * norm.cdf(d1) - dk * norm.cdf(d2))
    return float(dk * norm.cdf(-d2) - spot * norm.cdf(-d1))


def bs_iv(price: float, spot: float, strike: float, t_yr: float, rate: float, right: str):
    if price <= 0 or spot <= 0 or strike <= 0 or t_yr <= 0 or not math.isfinite(price):
        return None
    dk = strike * math.exp(-rate * t_yr)
    lo_b = max(0.0, spot - dk) if right == "C" else max(0.0, dk - spot)
    hi_b = spot if right == "C" else dk
    if price <= lo_b + 1e-6 or price >= hi_b - 1e-6:
        return None
    f_lo = bs_price(spot, strike, t_yr, 1e-4, rate, right) - price
    f_hi = bs_price(spot, strike, t_yr, 5.0, rate, right) - price
    if f_lo * f_hi > 0:
        return None
    try:
        return float(brentq(lambda v: bs_price(spot, strike, t_yr, v, rate, right) - price, 1e-4, 5.0, xtol=1e-6, maxiter=100))
    except Exception:
        return None


def bs_greeks(spot: float, strike: float, t_yr: float, vol: float, rate: float, right: str):
    st = math.sqrt(t_yr)
    d1 = (math.log(spot / strike) + (rate + 0.5 * vol * vol) * t_yr) / (vol * st)
    d2 = d1 - vol * st
    pdf1 = float(norm.pdf(d1))
    dk = strike * math.exp(-rate * t_yr)
    gamma = pdf1 / (spot * vol * st)
    vega_1pt = spot * pdf1 * st * 0.01
    if right == "C":
        delta = float(norm.cdf(d1))
        theta_yr = -(spot * pdf1 * vol) / (2.0 * st) - rate * dk * float(norm.cdf(d2))
    else:
        delta = float(norm.cdf(d1) - 1.0)
        theta_yr = -(spot * pdf1 * vol) / (2.0 * st) + rate * dk * float(norm.cdf(-d2))
    return delta, gamma, theta_yr / 365.0, vega_1pt


def clustered_t(rets, e_dates, x_dates):
    r = np.asarray(rets, dtype=float)
    ok = np.isfinite(r)
    n_ok = int(ok.sum())
    if n_ok < 3:
        return float("nan")
    r = r[ok]
    s = np.array([pd.Timestamp(d).toordinal() for d, v in zip(e_dates, ok) if v])
    e = np.array([pd.Timestamp(d).toordinal() for d, v in zip(x_dates, ok) if v])
    err = r - r.mean()
    ov = (s[:, None] <= e[None, :]) & (s[None, :] <= e[:, None])
    s_val = float(np.sum(np.outer(err, err) * ov))
    if s_val <= 0:
        return float("nan")
    return float(r.mean() / np.sqrt((len(r) / (len(r) - 1.0)) * s_val / (len(r) ** 2)))


def _pack_list(items):
    """Factor repeated keys out of a list of flat dicts into readable plain-text JSON."""
    if not items:
        return []
    cols = []
    seen = set()
    for d in items:
        for k in d:
            if k not in seen:
                seen.add(k)
                cols.append(k)
    return {"_t": "list", "c": cols, "r": [[d.get(k) for k in cols] for d in items]}


def _pack_map(mp):
    """Factor repeated keys out of a dict[label -> flat dict] into readable plain-text JSON."""
    if not mp:
        return {}
    cols = []
    seen = set()
    for d in mp.values():
        if isinstance(d, dict):
            for k in d:
                if k not in seen:
                    seen.add(k)
                    cols.append(k)
    return {"_t": "map", "c": cols, "r": {lbl: [d.get(k) for k in cols] for lbl, d in mp.items()}}


def _flat_dict(d):
    out = {}
    for k, v in d.items():
        if isinstance(v, dict):
            for kk, vv in v.items():
                out[f"{k}.{kk}"] = vv
        else:
            out[k] = v
    return out


class SmallAccountPreEarningsStudy(QCAlgorithm):
    def initialize(self):
        self.mode = MODE
        self.study_year = STUDY_YEAR
        if self.mode == "collect":
            self.set_start_date(self.study_year, 1, 1)
            self.set_end_date(self.study_year, 12, 31)
            self.set_cash(100000)
            self.spy = self.add_equity("SPY", Resolution.DAILY).symbol
            self.dv_sum: dict[str, float] = {}
            self.dv_cnt: dict[str, int] = {}
            self.px_samples: dict[str, list[float]] = {}
            self.eodhd_map: dict[tuple[str, date], str] = {}
            self.add_universe(self._on_coarse)
            self.add_universe(EODHDUpcomingEarnings, self._on_eodhd)
        else:
            self.set_start_date(2025, 12, 29)
            self.set_end_date(2025, 12, 31)
            self.set_cash(100000)
            self.spy = self.add_equity("SPY", Resolution.DAILY).symbol

    def _on_coarse(self, fundamental):
        sample_px = (self.time.weekday() == 2)
        for f in fundamental:
            try:
                px = float(f.price)
                dv = float(f.dollar_volume)
                if px >= MIN_PRICE and dv > 0:
                    tk = f.symbol.value.upper()
                    c = self.dv_cnt.get(tk, 0) + 1
                    self.dv_cnt[tk] = c
                    self.dv_sum[tk] = self.dv_sum.get(tk, 0.0) + dv
                    if sample_px or c <= 5:
                        lst = self.px_samples.get(tk)
                        if lst is None:
                            self.px_samples[tk] = [px]
                        elif len(lst) < 70:
                            lst.append(px)
            except Exception:
                continue
        return []

    def _on_eodhd(self, items):
        y_start, y_end = date(self.study_year, 1, 1), date(self.study_year, 12, 31)
        for it in items:
            tk = it.symbol.value.upper()
            rd = it.report_date.date()
            if y_start <= rd <= y_end:
                rt = str(it.report_time).upper() if it.report_time is not None else "UNKNOWN"
                key = (tk, rd)
                if key not in self.eodhd_map or self.eodhd_map[key] == "UNKNOWN":
                    self.eodhd_map[key] = "AMC" if "AFTER" in rt else ("BMO" if "BEFORE" in rt else "UNKNOWN")
        return []

    def _shift(self, days, anchor, offset):
        idx = bisect.bisect_left(days, anchor)
        t = idx + offset
        return days[t] if 0 <= t < len(days) else None

    def _exit_date_bmo_amc(self, days, day_set, ed, rt):
        if rt == "AMC" and ed in day_set:
            return ed
        return self._shift(days, ed, -1)

    def _t_yr(self, dt, exp):
        return max((datetime(exp.year, exp.month, exp.day, 16, 0) - dt).total_seconds(), 0.0) / (365.0 * 86400.0)

    def _daily_series(self, sym, mode):
        df = self.history(
            TradeBar,
            sym,
            datetime(self.study_year - 1, 11, 15),
            datetime(self.study_year, 12, 31),
            Resolution.DAILY,
            data_normalization_mode=mode,
        )
        out = {}
        if df is None or df.empty or "close" not in df.columns:
            return out
        for idx, val in df["close"].items():
            if pd.notna(val) and float(val) > 0:
                ts = idx[-1] if isinstance(idx, tuple) else idx
                out[pd.Timestamp(ts).date()] = float(val)
        return out

    def _rv_20d(self, adj_map, days, as_of_d):
        idx = bisect.bisect_right(days, as_of_d) - 1
        if idx < 20:
            return float("nan")
        closes = [adj_map[days[i]] for i in range(idx - 20, idx + 1) if days[i] in adj_map]
        if len(closes) < 16:
            return float("nan")
        rets = np.diff(np.log(np.asarray(closes, dtype=float)))
        return float(np.std(rets, ddof=1) * math.sqrt(252.0)) if len(rets) >= 15 else float("nan")

    def _fetch_quotes(self, leg_syms, dt):
        df = self.history(QuoteBar, leg_syms, dt - timedelta(minutes=15), dt, Resolution.MINUTE)
        out = {}
        if df is None or df.empty:
            return out
        sym_map = {s.value: s for s in leg_syms}
        for idx, row in df.iterrows():
            parts = idx if isinstance(idx, tuple) else (idx,)
            bar_dt = pd.Timestamp(parts[-1]).to_pydatetime()
            if bar_dt > dt:
                continue
            sym_val = None
            for p in parts[:-1]:
                sv = p.value if hasattr(p, "value") else str(p)
                if sv in sym_map:
                    sym_val = sv
                    break
            if sym_val is None:
                continue
            bid = float(row["bidclose"]) if "bidclose" in row and pd.notna(row["bidclose"]) else np.nan
            ask = float(row["askclose"]) if "askclose" in row and pd.notna(row["askclose"]) else np.nan
            if sym_val not in out or bar_dt >= out[sym_val][0]:
                valid = np.isfinite(bid) and np.isfinite(ask) and bid > 0.0 and ask > bid
                out[sym_val] = (bar_dt, bid, ask, valid)
        return out

    def on_end_of_algorithm(self):
        if self.mode == "collect":
            self._run_collect()
        else:
            self._run_analyze()

    def _run_collect(self):
        yr = self.study_year
        spy_hist = self.history(
            self.spy,
            datetime(yr - 1, 11, 15),
            datetime(yr, 12, 31),
            Resolution.DAILY,
        )
        days = sorted({pd.Timestamp(ts).date() for ts in spy_hist.index.get_level_values(-1)})
        day_set = set(days)

        ev_tickers = {tk for tk, _ in self.eodhd_map}
        ranked = []
        for tk in ev_tickers:
            cnt = self.dv_cnt.get(tk, 0)
            pxs = self.px_samples.get(tk)
            if cnt >= 20 and pxs:
                ranked.append((self.dv_sum[tk] / cnt, tk, float(np.median(pxs))))
        ranked.sort(reverse=True)

        ticker_meta = {}
        for idx, (avg_dvol, tk, med_px) in enumerate(ranked):
            rank = idx + 1
            if rank <= 100 and med_px >= 15.0:
                ticker_meta[tk] = ("top100_px15", rank, avg_dvol, med_px)
            elif rank <= 100 and 5.0 <= med_px < 15.0:
                ticker_meta[tk] = ("top100_lowpx", rank, avg_dvol, med_px)
            elif 101 <= rank <= 300 and 5.0 <= med_px <= 60.0:
                ticker_meta[tk] = ("rank101_300_lowpx", rank, avg_dvol, med_px)

        y_min_en, y_max_ex = date(yr, 1, 2), date(yr, 12, 31)
        tier_events = {"top100_px15": [], "top100_lowpx": [], "rank101_300_lowpx": []}
        for (tk, ed), rt in sorted(self.eodhd_map.items(), key=lambda x: (x[0][1], x[0][0])):
            meta = ticker_meta.get(tk)
            if meta is None:
                continue
            ex_d = self._exit_date_bmo_amc(days, day_set, ed, rt)
            en_d = self._shift(days, ex_d, -ENTRY_DAYS_BEFORE) if ex_d else None
            if ex_d and en_d and en_d >= y_min_en and ex_d <= y_max_ex:
                tier_events[meta[0]].append((tk, ed, rt, en_d, ex_d, meta[0], meta[1], meta[2]))

        r101_all = len(tier_events["rank101_300_lowpx"])
        if r101_all > MAX_RANK101_300_EVENTS:
            idxs = np.linspace(0, r101_all - 1, MAX_RANK101_300_EVENTS, dtype=int)
            tier_events["rank101_300_lowpx"] = [tier_events["rank101_300_lowpx"][i] for i in idxs]

        events = sorted(
            tier_events["top100_px15"] + tier_events["top100_lowpx"] + tier_events["rank101_300_lowpx"],
            key=lambda x: (x[1], x[0]),
        )

        skips = {"no_daily": 0, "corp_action": 0, "no_chain": 0, "no_expiry": 0, "err": 0}
        inv_q = {v: 0 for v in VEHICLES}
        ok_v = {v: 0 for v in VEHICLES}
        no_strike_v = {v: 0 for v in VEHICLES}
        tier_ev_cnt = {t: len(tier_events[t]) for t in tier_events}
        q_ev_cnt = {}

        eq_sym_cache = {}
        eq_raw_cache = {}
        eq_adj_cache = {}
        rows = []

        for tk, ed, rt, en_d, ex_d, tier, rank, avg_dvol in events:
            qtr = f"{ed.year}Q{(ed.month - 1) // 3 + 1}"
            q_ev_cnt[qtr] = q_ev_cnt.get(qtr, 0) + 1
            added = []
            try:
                if tk not in eq_sym_cache:
                    eq = self.add_equity(tk, Resolution.MINUTE, data_normalization_mode=DataNormalizationMode.RAW)
                    eq.set_data_normalization_mode(DataNormalizationMode.RAW)
                    eq_sym_cache[tk] = eq.symbol
                    eq_raw_cache[tk] = self._daily_series(eq.symbol, DataNormalizationMode.RAW)
                    eq_adj_cache[tk] = self._daily_series(eq.symbol, DataNormalizationMode.ADJUSTED)
                eq_sym = eq_sym_cache[tk]
                raw_map, adj_map = eq_raw_cache[tk], eq_adj_cache[tk]
                if en_d not in raw_map or ex_d not in raw_map or en_d not in adj_map or ex_d not in adj_map:
                    skips["no_daily"] += 1
                    continue

                spot_e, spot_x = raw_map[en_d], raw_map[ex_d]
                if abs((spot_x / spot_e - 1.0) - (adj_map[ex_d] / adj_map[en_d] - 1.0)) > 0.02:
                    skips["corp_action"] += 1
                    continue

                en_dt = datetime(en_d.year, en_d.month, en_d.day, *ENTRY_TIME)
                ex_dt = datetime(ex_d.year, ex_d.month, ex_d.day, *EXIT_TIME)
                dt_days = (ex_dt - en_dt).total_seconds() / 86400.0
                chain = list(self.option_chain_provider.get_option_contract_list(eq_sym, en_dt))
                if not chain:
                    skips["no_chain"] += 1
                    continue

                by_exp = {}
                for s in chain:
                    exp = s.id.date.date()
                    r_str = "C" if s.id.option_right == OptionRight.CALL else "P"
                    by_exp.setdefault(exp, {"C": {}, "P": {}})[r_str][float(s.id.strike_price)] = s
                exps = sorted(by_exp)

                f_exp = next(
                    (e for e in exps if e > ed and (e - ex_d).days >= MIN_EXIT_DTE and (e - en_d).days <= MIN_FRONT_MAX_DTE),
                    None,
                )
                m_exp = next(
                    (e for e in exps if (f_exp is None or e > f_exp) and MIN_MONTHLY_DTE <= (e - en_d).days <= MAX_MONTHLY_DTE),
                    None,
                )
                if f_exp is None and m_exp is None:
                    skips["no_expiry"] += 1
                    continue

                specs = {}
                if m_exp is not None:
                    mc_map, mp_map = by_exp[m_exp]["C"], by_exp[m_exp]["P"]
                    both_m = sorted(set(mc_map) & set(mp_map))
                    if both_m:
                        k_atm = min(both_m, key=lambda k: abs(k - spot_e))
                        specs["straddle_monthly"] = ("monthly", m_exp, k_atm, k_atm, mp_map[k_atm], mc_map[k_atm])
                    else:
                        no_strike_v["straddle_monthly"] += 1
                    for vname, pct in (("strangle_5pct_monthly", 0.05), ("strangle_10pct_monthly", 0.10)):
                        kp = max([k for k in mp_map if k <= (1.0 - pct) * spot_e], default=None)
                        kc = min([k for k in mc_map if k >= (1.0 + pct) * spot_e], default=None)
                        if kp is not None and kc is not None and kp < kc:
                            specs[vname] = ("monthly", m_exp, kp, kc, mp_map[kp], mc_map[kc])
                        else:
                            no_strike_v[vname] += 1
                else:
                    for vname in ("straddle_monthly", "strangle_5pct_monthly", "strangle_10pct_monthly"):
                        no_strike_v[vname] += 1

                if f_exp is not None:
                    fc_map, fp_map = by_exp[f_exp]["C"], by_exp[f_exp]["P"]
                    both_f = sorted(set(fc_map) & set(fp_map))
                    if both_f:
                        k_atm = min(both_f, key=lambda k: abs(k - spot_e))
                        specs["straddle_front"] = ("front", f_exp, k_atm, k_atm, fp_map[k_atm], fc_map[k_atm])
                    else:
                        no_strike_v["straddle_front"] += 1
                    kp = max([k for k in fp_map if k <= 0.95 * spot_e], default=None)
                    kc = min([k for k in fc_map if k >= 1.05 * spot_e], default=None)
                    if kp is not None and kc is not None and kp < kc:
                        specs["strangle_5pct_front"] = ("front", f_exp, kp, kc, fp_map[kp], fc_map[kc])
                    else:
                        no_strike_v["strangle_5pct_front"] += 1
                else:
                    no_strike_v["straddle_front"] += 1
                    no_strike_v["strangle_5pct_front"] += 1

                if not specs:
                    continue

                uniq_syms = list({s.value: s for (_, _, _, _, p_s, c_s) in specs.values() for s in (p_s, c_s)}.values())
                for s in uniq_syms:
                    self.add_option_contract(s, Resolution.MINUTE)
                    added.append(s)

                qe_map = self._fetch_quotes(uniq_syms, en_dt)
                qx_map = self._fetch_quotes(uniq_syms, ex_dt)
                rv20 = self._rv_20d(adj_map, days, en_d)

                # Term ratio uses front vs monthly ATM straddle entry mid IVs
                atm_iv = {}
                for vname, ek in (("straddle_front", "front"), ("straddle_monthly", "monthly")):
                    if vname not in specs:
                        continue
                    _, exp, kp, kc, p_s, c_s = specs[vname]
                    if p_s.value in qe_map and qe_map[p_s.value][3] and c_s.value in qe_map and qe_map[c_s.value][3]:
                        te = self._t_yr(en_dt, exp)
                        mp = 0.5 * (qe_map[p_s.value][1] + qe_map[p_s.value][2])
                        mc = 0.5 * (qe_map[c_s.value][1] + qe_map[c_s.value][2])
                        vals = [v for v in (bs_iv(mc, spot_e, kc, te, RATE, "C"), bs_iv(mp, spot_e, kp, te, RATE, "P")) if v is not None]
                        if vals:
                            atm_iv[ek] = float(np.mean(vals))
                term_ratio = (
                    atm_iv["front"] / atm_iv["monthly"]
                    if ("front" in atm_iv and "monthly" in atm_iv and atm_iv["monthly"] > 0)
                    else float("nan")
                )

                for vname, (ek, exp, kp, kc, p_s, c_s) in specs.items():
                    if not (
                        p_s.value in qe_map and qe_map[p_s.value][3]
                        and c_s.value in qe_map and qe_map[c_s.value][3]
                        and p_s.value in qx_map and qx_map[p_s.value][3]
                        and c_s.value in qx_map and qx_map[c_s.value][3]
                    ):
                        inv_q[vname] += 1
                        continue
                    qp_e, qc_e = qe_map[p_s.value], qe_map[c_s.value]
                    qp_x, qc_x = qx_map[p_s.value], qx_map[c_s.value]
                    mp_e, mc_e = 0.5 * (qp_e[1] + qp_e[2]), 0.5 * (qc_e[1] + qc_e[2])
                    mp_x, mc_x = 0.5 * (qp_x[1] + qp_x[2]), 0.5 * (qc_x[1] + qc_x[2])
                    debit = 100.0 * (mp_e + mc_e)
                    if debit <= 0.0:
                        inv_q[vname] += 1
                        continue
                    exit_val = 100.0 * (mp_x + mc_x)
                    gross_pnl = exit_val - debit
                    spd_p_e, spd_c_e = qp_e[2] - qp_e[1], qc_e[2] - qc_e[1]
                    spd_p_x, spd_c_x = qp_x[2] - qp_x[1], qc_x[2] - qc_x[1]
                    max_leg_spd_pct = max(spd_p_e / mp_e, spd_c_e / mc_e)
                    combo_spd_usd = 100.0 * (spd_p_e + spd_c_e)
                    combo_spd_pct = combo_spd_usd / debit
                    combo_hs_e = 50.0 * (spd_p_e + spd_c_e)
                    combo_hs_x = 50.0 * (spd_p_x + spd_c_x)
                    combo_hs_rt = combo_hs_e + combo_hs_x
                    leg_hs_e_cents = 25.0 * (spd_p_e + spd_c_e)
                    leg_hs_x_cents = 25.0 * (spd_p_x + spd_c_x)

                    te, tx = self._t_yr(en_dt, exp), self._t_yr(ex_dt, exp)
                    ic_e, ip_e = bs_iv(mc_e, spot_e, kc, te, RATE, "C"), bs_iv(mp_e, spot_e, kp, te, RATE, "P")
                    ic_x, ip_x = bs_iv(mc_x, spot_x, kc, tx, RATE, "C"), bs_iv(mp_x, spot_x, kp, tx, RATE, "P")
                    ev_iv = [v for v in (ic_e, ip_e) if v is not None]
                    xv_iv = [v for v in (ic_x, ip_x) if v is not None]
                    iv_e = float(np.mean(ev_iv)) if ev_iv else float("nan")
                    iv_x = float(np.mean(xv_iv)) if xv_iv else float("nan")
                    d_iv = (iv_x - iv_e) if (np.isfinite(iv_e) and np.isfinite(iv_x)) else float("nan")
                    d_im = (
                        iv_x * math.sqrt(tx) - iv_e * math.sqrt(te)
                        if (np.isfinite(iv_e) and np.isfinite(iv_x) and te > 0 and tx > 0)
                        else float("nan")
                    )

                    d_p = g_p = th_p = v_p = float("nan")
                    if None not in (ic_e, ip_e, ic_x, ip_x):
                        ds = spot_x - spot_e
                        d_p = g_p = th_p = v_p = 0.0
                        for right_s, k_s, iv0, iv1 in (("C", kc, ic_e, ic_x), ("P", kp, ip_e, ip_x)):
                            dl, gm, th, vg = bs_greeks(spot_e, k_s, te, iv0, RATE, right_s)
                            d_p += 100.0 * dl * ds
                            g_p += 50.0 * gm * ds * ds
                            th_p += 100.0 * th * dt_days
                            v_p += 100.0 * vg * (iv1 - iv0) * 100.0

                    ok_v[vname] += 1
                    rows.append({
                        "year": yr, "quarter": qtr, "symbol": tk, "ed": str(ed), "rt": rt,
                        "entry_date": str(en_d), "exit_date": str(ex_d),
                        "universe_tier": tier, "dvol_rank": rank, "avg_dvol": round(avg_dvol, 0),
                        "vehicle": vname, "expiry_kind": ek, "expiry_date": str(exp),
                        "dte_entry": (exp - en_d).days, "dte_exit": (exp - ex_d).days,
                        "spot_e": _r(spot_e, 4), "spot_x": _r(spot_x, 4),
                        "k_put": _r(kp, 4), "k_call": _r(kc, 4),
                        "debit": _r(debit, 2), "exit_val": _r(exit_val, 2),
                        "max_leg_spd_pct": _r(max_leg_spd_pct, 5),
                        "combo_spd_usd": _r(combo_spd_usd, 2),
                        "combo_spd_pct": _r(combo_spd_pct, 5),
                        "combo_hs_e": _r(combo_hs_e, 2),
                        "combo_hs_x": _r(combo_hs_x, 2),
                        "combo_hs_rt": _r(combo_hs_rt, 2),
                        "leg_hs_e_cents": _r(leg_hs_e_cents, 3),
                        "leg_hs_x_cents": _r(leg_hs_x_cents, 3),
                        "iv_e": _r(iv_e, 5), "iv_x": _r(iv_x, 5), "rv_20d": _r(rv20, 5),
                        "iv_rv_ratio": _r(iv_e / rv20, 4) if (np.isfinite(iv_e) and np.isfinite(rv20) and rv20 > 0) else None,
                        "term_ratio": _r(term_ratio, 4),
                        "delta_iv": _r(d_iv, 5), "delta_imp_move": _r(d_im, 5),
                        "delta_pnl": _r(d_p, 2), "gamma_pnl": _r(g_p, 2),
                        "theta_pnl": _r(th_p, 2), "vega_pnl": _r(v_p, 2),
                        "unexp_pnl": _r(gross_pnl - (d_p + g_p + th_p + v_p), 2) if np.isfinite(v_p) else None,
                        "gross_pnl": _r(gross_pnl, 2),
                        "gross_ret": _r(gross_pnl / debit, 5),
                    })
            except Exception as exc:
                skips["err"] += 1
                if skips["err"] <= 5:
                    self.log(f"ERR {tk} {ed}: {type(exc).__name__}: {exc}")
            finally:
                for s in added:
                    self.remove_security(s)

        df = pd.DataFrame(rows, columns=CSV_COLS)
        csv_str = df.to_csv(index=False)
        csv_key = f"{OS_PREFIX}/trades_{yr}.csv"
        saved_csv = self.object_store.save(csv_key, csv_str)

        funnel = {
            "year": yr,
            "eodhd_all": len(self.eodhd_map),
            "ranked_tickers": len(ranked),
            "tier_tickers": {
                t: sum(1 for v in ticker_meta.values() if v[0] == t)
                for t in ("top100_px15", "top100_lowpx", "rank101_300_lowpx")
            },
            "tier_events_raw_r101": r101_all,
            "tier_events_sampled": tier_ev_cnt,
            "total_events": len(events),
            "quarterly_events": dict(sorted(q_ev_cnt.items())),
            "skips": skips,
            "no_strike_by_vehicle": no_strike_v,
            "invalid_quote_by_vehicle": inv_q,
            "valid_rows_by_vehicle": ok_v,
            "total_rows": len(df),
            "csv_bytes": len(csv_str.encode("utf-8")),
            "saved_csv": bool(saved_csv),
            "top10": [tk for _, tk, _ in ranked[:10]],
            "lowpx_sample": [tk for _, tk, mp in ranked[:300] if mp < 25.0][:15],
        }
        f_key = f"{OS_PREFIX}/funnel_{yr}.json"
        saved_f = self.object_store.save(f_key, json.dumps(funnel, separators=(",", ":")))

        self.log(
            f"COLLECT{yr} saved_csv={saved_csv} saved_f={saved_f} rows={len(df)} bytes={funnel['csv_bytes']} "
            f"| eodhd={len(self.eodhd_map)} ev={len(events)} tiers={tier_ev_cnt} q={funnel['quarterly_events']}"
        )
        self.log(f"COLLECT{yr} skips={skips} no_strike={no_strike_v}")
        self.log(f"COLLECT{yr} inv_q={inv_q} ok_v={ok_v}")
        self.log(f"COLLECT{yr} top10={funnel['top10']} lowpx={funnel['lowpx_sample']}")

    def _build_t1_map(self):
        spy_hist = self.history(self.spy, datetime(2021, 12, 15), datetime(2026, 1, 15), Resolution.DAILY)
        days = sorted({pd.Timestamp(ts).date() for ts in spy_hist.index.get_level_values(-1)})
        t1_map = {}
        for i, d in enumerate(days):
            if i + 1 < len(days):
                t1_map[str(d)] = str(days[i + 1])
            else:
                nxt = d + timedelta(days=1)
                while nxt.weekday() >= 5:
                    nxt += timedelta(days=1)
                t1_map[str(d)] = str(nxt)
        return days, t1_map

    def _bin_stats(self, sub, include_greeks=False, include_cl_t=True):
        if sub.empty:
            return {"n": 0}
        gr = sub["gross_ret"].to_numpy(float)
        r000 = sub["ret_k000"].to_numpy(float)
        r025 = sub["ret_k025"].to_numpy(float)
        r050 = sub["ret_k050"].to_numpy(float)
        r100 = sub["ret_k100"].to_numpy(float)
        p025 = sub["pnl_k025"].to_numpy(float)
        deb = sub["debit"].to_numpy(float)
        spd = sub["combo_spd_pct"].to_numpy(float)
        ex3 = float(np.sort(r025)[::-1][3:].mean()) if len(r025) > 3 else float("nan")
        net_num = float(np.mean((sub["gross_pnl"].to_numpy(float) - COMM_RT) / deb))
        denom = float(np.mean(sub["combo_hs_rt"].to_numpy(float) / deb))
        be_k = net_num / denom if denom > 0 else float("nan")
        out = {
            "n": int(len(sub)),
            "spot_p50": _r(sub["spot_e"].median(), 1),
            "deb_p50": _r(np.median(deb), 0),
            "spd_p50": _r(np.median(spd) * 100, 2),
            "spd_p75": _r(np.quantile(spd, 0.75) * 100, 2),
            "hs_c_p50": _r(sub["leg_hs_e_cents"].median(), 2),
            "comm_pct": _r(np.mean(COMM_RT / deb) * 100, 2),
            "gr_mean": _r(gr.mean() * 100, 2),
            "gr_p50": _r(np.median(gr) * 100, 2),
            "k000": _r(r000.mean() * 100, 2),
            "k025": _r(r025.mean() * 100, 2),
            "k025_p50": _r(np.median(r025) * 100, 2),
            "k025_p10": _r(np.quantile(r025, 0.10) * 100, 1),
            "k025_p25": _r(np.quantile(r025, 0.25) * 100, 1),
            "k025_p75": _r(np.quantile(r025, 0.75) * 100, 1),
            "k025_p90": _r(np.quantile(r025, 0.90) * 100, 1),
            "win_k025": _r((r025 > 0).mean() * 100, 1),
            "ex3_k025": _r(ex3 * 100, 2),
            "k050": _r(r050.mean() * 100, 2),
            "k100": _r(r100.mean() * 100, 2),
            "pnl_k025": _r(p025.mean(), 1),
            "pnl_k025_p50": _r(np.median(p025), 1),
            "be_k": _r(be_k, 2),
        }
        if include_cl_t:
            out["t_cl"] = _r(clustered_t(r025, sub["entry_date"], sub["exit_date"]), 2)
        if include_greeks:
            g = sub.dropna(subset=["vega_pnl"])
            if not g.empty:
                out["v_pnl"] = _r(g["vega_pnl"].mean(), 1)
                out["th_pnl"] = _r(g["theta_pnl"].mean(), 1)
                out["g_pnl"] = _r(g["gamma_pnl"].mean(), 1)
        return out

    def _compact_bin(self, sub):
        if sub.empty:
            return {"n": 0}
        r025 = sub["ret_k025"].to_numpy(float)
        return {
            "n": int(len(sub)),
            "k025": _r(r025.mean() * 100, 2),
            "p25": _r(np.quantile(r025, 0.25) * 100, 1),
            "p50": _r(np.median(r025) * 100, 1),
            "p75": _r(np.quantile(r025, 0.75) * 100, 1),
            "win": _r((r025 > 0).mean() * 100, 1),
            "k050": _r(sub["ret_k050"].mean() * 100, 2),
            "k100": _r(sub["ret_k100"].mean() * 100, 2),
            "gr": _r(sub["gross_ret"].mean() * 100, 2),
            "spd": _r(sub["combo_spd_pct"].median() * 100, 2),
            "deb": _r(sub["debit"].median(), 0),
        }

    def _hist_data(self, arr, edges):
        v = np.asarray(arr, dtype=float)
        v = v[np.isfinite(v)]
        if len(v) == 0:
            return {"n": 0, "edges": edges, "counts": []}
        cnts, _ = np.histogram(np.clip(v, edges[0], edges[-1] - 1e-9), bins=edges)
        return {
            "n": int(len(v)),
            "edges": edges,
            "counts": [int(c) for c in cnts],
            "mean": _r(v.mean(), 3),
            "p10": _r(np.quantile(v, 0.10), 3),
            "p50": _r(np.median(v), 3),
            "p90": _r(np.quantile(v, 0.90), 3),
        }

    def _prep_sim_trades(self, sub, k, t1_map):
        if sub.empty:
            return {}, []
        deb = sub["debit"].to_numpy(float)
        exv = sub["exit_val"].to_numpy(float)
        hse = sub["combo_hs_e"].to_numpy(float)
        hsx = sub["combo_hs_x"].to_numpy(float)
        spd = sub["combo_spd_pct"].to_numpy(float)
        rank = sub["dvol_rank"].to_numpy(int)
        en = sub["entry_date"].tolist()
        ex = sub["exit_date"].tolist()
        by_en = {}
        dates_set = set()
        for i in range(len(sub)):
            ec = deb[i] + k * hse[i] + COMM_ENTRY
            xp = max(0.0, exv[i] - k * hsx[i] - COMM_EXIT)
            sp_rt = k * (hse[i] + hsx[i])
            sd = t1_map.get(ex[i], ex[i])
            by_en.setdefault(en[i], []).append((ec, xp, sp_rt, ex[i], sd, spd[i], rank[i]))
            dates_set.add(en[i])
            dates_set.add(ex[i])
            dates_set.add(sd)
        return by_en, sorted(dates_set)

    def _sim_once(self, by_en, active_dates, start_cap, max_conc, max_pos_frac, mode, rng=None, track_monthly=False):
        settled = float(start_cap)
        pending = {}   # settle_date -> cash amount
        open_pos = []  # (exit_date, qty, entry_cost, exit_proc, sp_rt, pnl)
        taken = 0
        missed_cash = 0
        missed_slot = 0
        total_comm = 0.0
        total_spread = 0.0
        yr_pnl = {"2022": 0.0, "2023": 0.0, "2024": 0.0, "2025": 0.0}
        trade_pnls = []
        peak_eq = float(start_cap)
        max_dd = 0.0
        cur_streak = 0
        worst_streak = 0
        conc_sum = 0
        peak_conc = 0
        monthly = {}
        hit_lock250 = False
        hit_lock500 = False
        hit_dd50 = False

        for d in active_dates:
            # 1. Settle T+1 proceeds
            if d in pending:
                settled += pending.pop(d)
            # 2. Exit positions closing on d (cash settles T+1, slot frees immediately on exit close)
            if open_pos:
                still = []
                for ex_d, qty, ec, xp, sp_rt, sd, pnl in open_pos:
                    if ex_d == d:
                        pending[sd] = pending.get(sd, 0.0) + qty * xp
                        trade_pnls.append(pnl)
                        yr = ex_d[:4]
                        if yr in yr_pnl:
                            yr_pnl[yr] += pnl
                        if pnl < 0:
                            cur_streak += 1
                            if cur_streak > worst_streak:
                                worst_streak = cur_streak
                        else:
                            cur_streak = 0
                    else:
                        still.append((ex_d, qty, ec, xp, sp_rt, sd, pnl))
                open_pos = still
            # 3. Enter new candidates on d (strictly settled cash only -> no GFV)
            cands = by_en.get(d)
            if cands and len(open_pos) < max_conc:
                if mode == "tightest":
                    order = sorted(cands, key=lambda t: (t[5], t[6]))
                elif mode == "dvol":
                    order = sorted(cands, key=lambda t: (t[6], t[5]))
                else:
                    order = list(cands)
                    rng.shuffle(order)
                for ec, xp, sp_rt, ex_d, sd, spd_v, rk_v in order:
                    if len(open_pos) >= max_conc:
                        missed_slot += 1
                        continue
                    total_eq_now = settled + sum(pending.values()) + sum(p[1] * p[2] for p in open_pos)
                    budget = min(settled, max_pos_frac * total_eq_now)
                    if ec <= budget:
                        qty = int(budget // ec) if start_cap > 1000.0 else 1
                        if qty < 1 or qty * ec > settled:
                            missed_cash += 1
                            continue
                        settled -= qty * ec
                        pnl = qty * (xp - ec)
                        open_pos.append((ex_d, qty, ec, xp, sp_rt, sd, pnl))
                        taken += 1
                        total_comm += qty * COMM_RT
                        total_spread += qty * sp_rt
                    else:
                        missed_cash += 1
            elif cands:
                missed_slot += len(cands)

            conc_sum += len(open_pos)
            if len(open_pos) > peak_conc:
                peak_conc = len(open_pos)
            eq_now = settled + sum(pending.values()) + sum(p[1] * p[2] for p in open_pos)
            if eq_now > peak_eq:
                peak_eq = eq_now
            dd = (peak_eq - eq_now) / peak_eq if peak_eq > 0 else 0.0
            if dd > max_dd:
                max_dd = dd
            if dd >= 0.50:
                hit_dd50 = True
            if eq_now < 250.0:
                hit_lock250 = True
            if eq_now < 500.0:
                hit_lock500 = True
            if track_monthly:
                monthly[d[:7]] = round(eq_now, 1)

        # Final liquidation mark
        final_eq = settled + sum(pending.values()) + sum(p[1] * p[3] for p in open_pos)
        for _, _, _, _, _, _, pnl in open_pos:
            trade_pnls.append(pnl)
        if final_eq < peak_eq and peak_eq > 0:
            dd = (peak_eq - final_eq) / peak_eq
            if dd > max_dd:
                max_dd = dd
        n_days = max(1, len(active_dates))
        out = {
            "final_eq": final_eq,
            "max_dd": max_dd,
            "worst_streak": worst_streak,
            "taken": taken,
            "missed_cash": missed_cash,
            "missed_slot": missed_slot,
            "total_comm": total_comm,
            "total_spread": total_spread,
            "avg_conc": conc_sum / n_days,
            "peak_conc": peak_conc,
            "hit_dd50": hit_dd50,
            "hit_lock250": hit_lock250,
            "hit_lock500": hit_lock500,
            "yr_pnl": yr_pnl,
            "trade_pnls": trade_pnls,
        }
        if track_monthly:
            out["monthly"] = monthly
        return out

    def _weekly_bootstrap(self, sub, k, start_cap, max_conc, max_pos_frac, n_trials=1000, seed=42):
        if sub.empty or len(sub) < 10:
            return {}
        deb = sub["debit"].to_numpy(float)
        exv = sub["exit_val"].to_numpy(float)
        hse = sub["combo_hs_e"].to_numpy(float)
        hsx = sub["combo_hs_x"].to_numpy(float)
        en = pd.to_datetime(sub["entry_date"])
        iso_wk = (en.dt.isocalendar().year.astype(str) + "-W" + en.dt.isocalendar().week.astype(str).str.zfill(2)).tolist()
        wk_rets = {}
        for i, wk in enumerate(iso_wk):
            ec = deb[i] + k * hse[i] + COMM_ENTRY
            xp = max(0.0, exv[i] - k * hsx[i] - COMM_EXIT)
            wk_rets.setdefault(wk, []).append((ec, xp - ec))
        wk_list = list(wk_rets.values())
        n_wks = len(wk_list)
        if n_wks < 5:
            return {}
        # Number of earnings weeks per 4-year path
        sample_len = min(n_wks, 200)
        rng = random.Random(seed)
        finals = []
        max_dds = []
        streaks = []
        dd50 = 0
        lock250 = 0
        lock500 = 0
        for _ in range(n_trials):
            eq = float(start_cap)
            pk = eq
            mdd = 0.0
            st = 0
            wst = 0
            h50 = h250 = h500 = False
            for _w in range(sample_len):
                wk_trades = wk_list[rng.randrange(n_wks)]
                # Take up to max_conc affordable trades within this week
                taken_w = 0
                cap_wk = eq
                for ec, pnl1 in wk_trades:
                    if taken_w >= max_conc:
                        break
                    budget = min(cap_wk, max_pos_frac * eq)
                    if ec <= budget:
                        qty = int(budget // ec) if start_cap > 1000.0 else 1
                        if qty >= 1 and qty * ec <= cap_wk:
                            cap_wk -= qty * ec
                            pnl = qty * pnl1
                            eq += pnl
                            taken_w += 1
                            if pnl < 0:
                                st += 1
                                if st > wst:
                                    wst = st
                            else:
                                st = 0
                if eq > pk:
                    pk = eq
                dd = (pk - eq) / pk if pk > 0 else 1.0
                if dd > mdd:
                    mdd = dd
                if dd >= 0.50:
                    h50 = True
                if eq < 250.0:
                    h250 = True
                if eq < 500.0:
                    h500 = True
            finals.append(eq)
            max_dds.append(mdd)
            streaks.append(wst)
            if h50:
                dd50 += 1
            if h250:
                lock250 += 1
            if h500:
                lock500 += 1
        finals = np.asarray(finals)
        max_dds = np.asarray(max_dds)
        streaks = np.asarray(streaks)
        return {
            "n_wks": n_wks,
            "eq_p10": _r(np.quantile(finals, 0.10), 0),
            "eq_p50": _r(np.median(finals), 0),
            "eq_p90": _r(np.quantile(finals, 0.90), 0),
            "dd_p50": _r(np.median(max_dds) * 100, 1),
            "dd_p95": _r(np.quantile(max_dds, 0.95) * 100, 1),
            "streak_p50": int(np.median(streaks)),
            "streak_p95": int(np.quantile(streaks, 0.95)),
            "p_dd50": _r(dd50 / n_trials * 100, 1),
            "p_lock250": _r(lock250 / n_trials * 100, 1),
            "p_lock500": _r(lock500 / n_trials * 100, 1),
        }

    def _run_portfolio_case(self, label, sub, k, start_cap, max_conc, max_pos_frac, t1_map, mc_seeds=200, do_boot=True, track_monthly=False):
        by_en, active_dates = self._prep_sim_trades(sub, k, t1_map)
        if not active_dates:
            return {"label": label, "n_pool": 0}
        res_t = self._sim_once(by_en, active_dates, start_cap, max_conc, max_pos_frac, "tightest", track_monthly=track_monthly)
        res_d = self._sim_once(by_en, active_dates, start_cap, max_conc, max_pos_frac, "dvol", track_monthly=False)
        mc_eq, mc_dd, mc_st = [], [], []
        mc_dd50 = mc_l250 = mc_l500 = 0
        for sd in range(mc_seeds):
            r = self._sim_once(by_en, active_dates, start_cap, max_conc, max_pos_frac, "random", rng=random.Random(1000 + sd))
            mc_eq.append(r["final_eq"])
            mc_dd.append(r["max_dd"])
            mc_st.append(r["worst_streak"])
            if r["hit_dd50"]:
                mc_dd50 += 1
            if r["hit_lock250"]:
                mc_l250 += 1
            if r["hit_lock500"]:
                mc_l500 += 1
        mc_eq = np.asarray(mc_eq)
        mc_dd = np.asarray(mc_dd)
        mc_st = np.asarray(mc_st)
        cagr_t = ((max(res_t["final_eq"], 1.0) / start_cap) ** 0.25 - 1.0) * 100.0
        out = {
            "label": label,
            "k": k,
            "cap": start_cap,
            "conc": max_conc,
            "frac": max_pos_frac,
            "n_pool": int(len(sub)),
            "t_final": _r(res_t["final_eq"], 1),
            "t_ann_pnl": _r((res_t["final_eq"] - start_cap) / 4.0, 1),
            "t_cagr": _r(cagr_t, 2),
            "t_dd": _r(res_t["max_dd"] * 100, 1),
            "t_streak": res_t["worst_streak"],
            "t_taken": res_t["taken"],
            "t_miss_cash": res_t["missed_cash"],
            "t_miss_slot": res_t["missed_slot"],
            "t_comm": _r(res_t["total_comm"], 1),
            "t_spread": _r(res_t["total_spread"], 1),
            "t_avg_conc": _r(res_t["avg_conc"], 2),
            "t_peak_conc": res_t["peak_conc"],
            "t_yr": {y: _r(v, 1) for y, v in res_t["yr_pnl"].items()},
            "d_final": _r(res_d["final_eq"], 1),
            "d_dd": _r(res_d["max_dd"] * 100, 1),
            "d_taken": res_d["taken"],
            "mc_p10": _r(np.quantile(mc_eq, 0.10), 1),
            "mc_p50": _r(np.median(mc_eq), 1),
            "mc_p90": _r(np.quantile(mc_eq, 0.90), 1),
            "mc_dd_p50": _r(np.median(mc_dd) * 100, 1),
            "mc_dd_p90": _r(np.quantile(mc_dd, 0.90) * 100, 1),
            "mc_streak_p90": int(np.quantile(mc_st, 0.90)),
            "mc_p_dd50": _r(mc_dd50 / mc_seeds * 100, 1),
            "mc_p_lock250": _r(mc_l250 / mc_seeds * 100, 1),
            "mc_p_lock500": _r(mc_l500 / mc_seeds * 100, 1),
        }
        if do_boot:
            out["boot"] = self._weekly_bootstrap(sub, k, start_cap, max_conc, max_pos_frac, n_trials=1000)
        if track_monthly:
            out["monthly"] = res_t["monthly"]
        return out

    def _run_analyze(self):
        days, t1_map = self._build_t1_map()
        dfs = []
        funnels = {}
        for yr in YEARS:
            ck = f"{OS_PREFIX}/trades_{yr}.csv"
            fk = f"{OS_PREFIX}/funnel_{yr}.json"
            if not self.object_store.contains_key(ck):
                self.log(f"WARN: missing ObjectStore key {ck}")
                continue
            txt = self.object_store.read(ck)
            part = pd.read_csv(io.StringIO(txt))
            dfs.append(part)
            if self.object_store.contains_key(fk):
                funnels[str(yr)] = json.loads(self.object_store.read(fk))
            else:
                funnels[str(yr)] = {"rows": int(len(part))}

        if not dfs:
            self.log("FATAL: no collected CSV files found in ObjectStore.")
            return

        df = pd.concat(dfs, ignore_index=True)
        for col in ("debit", "exit_val", "combo_hs_e", "combo_hs_x", "combo_hs_rt", "gross_pnl", "gross_ret",
                    "combo_spd_pct", "max_leg_spd_pct", "spot_e", "iv_e", "iv_rv_ratio", "term_ratio",
                    "delta_iv", "delta_imp_move", "vega_pnl", "theta_pnl", "gamma_pnl", "leg_hs_e_cents"):
            df[col] = pd.to_numeric(df[col], errors="coerce")
        df = df[df["debit"] > 0].copy()

        for k in FILL_KS:
            tag = f"k{int(k * 100):03d}"
            df[f"pnl_{tag}"] = df["gross_pnl"] - k * df["combo_hs_rt"] - COMM_RT
            df[f"ret_{tag}"] = df[f"pnl_{tag}"] / df["debit"]

        df["is_tight10"] = (df["combo_spd_pct"] <= 0.10) & (df["max_leg_spd_pct"] <= 0.06)
        df["is_top100"] = df["universe_tier"] == "top100_px15"
        df["is_all_liq"] = True

        n_lt50 = int((df["debit"] < 50.0).sum())
        fb22 = set(df[(df["year"] == 2022) & (df["symbol"] == "FB")]["ed"].astype(str))
        mt22 = set(df[(df["year"] == 2022) & (df["symbol"] == "META")]["ed"].astype(str))
        fb_meta_ov = len(fb22 & mt22)
        self.log(f"ANL rows={len(df)} lt50={n_lt50} yrs={sorted(df['year'].unique().tolist())} fb_meta_ov={fb_meta_ov}")

        baseline_4yr = {}
        sm_t100_t10 = df[(df["vehicle"] == "straddle_monthly") & df["is_top100"] & df["is_tight10"]]
        st5_spd5 = df[(df["vehicle"] == "strangle_5pct_monthly") & (df["combo_spd_pct"] <= 0.05) & (df["debit"] >= 50)]
        sm_spd5 = df[(df["vehicle"] == "straddle_monthly") & (df["combo_spd_pct"] <= 0.05) & (df["debit"] >= 50)]
        b_defs = [
            ("R3_W10m_spd<=3%", sm_t100_t10[sm_t100_t10["combo_spd_pct"] <= 0.03]),
            ("R5_W10m_tight10", sm_t100_t10),
            ("R1_W10m_IVRV<=1.10", sm_t100_t10[sm_t100_t10["iv_rv_ratio"] <= 1.10]),
            ("CAND_ST5m_spd5_all", st5_spd5),
            ("CAND_ST5m_spd5_le500", st5_spd5[st5_spd5["debit"] <= 500]),
            ("CAND_ST5m_spd5_gt500", st5_spd5[st5_spd5["debit"] > 500]),
            ("CAND_SM_spd5_le500", sm_spd5[sm_spd5["debit"] <= 500]),
            ("CAND_SM_spd5_le1000", sm_spd5[sm_spd5["debit"] <= 1000]),
        ]
        for rname, sub_r in b_defs:
            by_y = {str(y): self._bin_stats(sub_r[sub_r["year"] == y], include_greeks=True, include_cl_t=True) for y in YEARS}
            baseline_4yr[rname] = {"pooled": self._bin_stats(sub_r, include_greeks=True, include_cl_t=True), "by_year": by_y}
            p = baseline_4yr[rname]["pooled"]
            self.log(f"B4Y {rname:20s} n={p['n']:3d} k025={p.get('k025')}% k050={p.get('k050')}% t={p.get('t_cl')} "
                     + " ".join(f"{y%100}:{by_y[str(y)].get('k025')}" for y in YEARS))

        afford = {}
        for uni_name, u_mask in (("top100_px15", df["is_top100"]), ("all_liquid", df["is_all_liq"])):
            afford[uni_name] = {}
            for qual_name, q_mask in (("all_quotes", pd.Series(True, index=df.index)), ("tight10", df["is_tight10"])):
                afford[uni_name][qual_name] = {}
                for v in VEHICLES:
                    sub = df[(df["vehicle"] == v) & u_mask & q_mask]
                    if sub.empty:
                        continue
                    deb = sub["debit"].to_numpy(float)
                    pct_le = {str(th): _r((deb <= th).mean() * 100, 1) for th in AFFORD_THRESHOLDS}
                    n_le = {str(th): int((deb <= th).sum()) for th in AFFORD_THRESHOLDS}
                    afford[uni_name][qual_name][v] = {
                        "n": int(len(sub)), "pct_le": pct_le, "n_le": n_le,
                        "q": {"p10": _r(np.quantile(deb, 0.10), 0), "p25": _r(np.quantile(deb, 0.25), 0),
                              "p50": _r(np.median(deb), 0), "p75": _r(np.quantile(deb, 0.75), 0), "p90": _r(np.quantile(deb, 0.90), 0)},
                    }

        debit_bins_out = {}
        for uni_name, u_mask in (("all_liquid", df["is_all_liq"]), ("top100_px15", df["is_top100"])):
            debit_bins_out[uni_name] = {}
            for v in VEHICLES:
                if uni_name == "top100_px15" and v not in ("straddle_monthly", "strangle_5pct_monthly"):
                    continue
                base = df[(df["vehicle"] == v) & u_mask]
                pooled_b = {lbl: self._bin_stats(base[(base["debit"] >= lo) & (base["debit"] < hi)],
                                                 include_greeks=(v == "straddle_monthly"), include_cl_t=True)
                            for (lo, hi), lbl in zip(DEBIT_BINS, DEBIT_LABELS)}
                entry = {"pooled": pooled_b}
                if v in ("straddle_monthly", "strangle_5pct_monthly", "straddle_front") and uni_name == "all_liquid":
                    entry["by_year"] = {
                        str(yr): {lbl: self._compact_bin(base[(base["year"] == yr) & (base["debit"] >= lo) & (base["debit"] < hi)])
                                  for (lo, hi), lbl in zip(DEBIT_BINS, DEBIT_LABELS)}
                        for yr in YEARS
                    }
                debit_bins_out[uni_name][v] = entry

        drag_out = {}
        for qual_name, q_mask in (("all_quotes", pd.Series(True, index=df.index)), ("tight10", df["is_tight10"])):
            drag_out[qual_name] = {}
            for v in VEHICLES:
                base = df[(df["vehicle"] == v) & q_mask]
                rows_d = {}
                for (lo, hi), lbl in zip(DRAG_BINS, DRAG_LABELS):
                    sb = base[(base["debit"] >= lo) & (base["debit"] < hi)]
                    if sb.empty:
                        rows_d[lbl] = {"n": 0}
                        continue
                    deb, hsrt = sb["debit"].to_numpy(float), sb["combo_hs_rt"].to_numpy(float)
                    gp, gr = sb["gross_pnl"].to_numpy(float), sb["gross_ret"].to_numpy(float)
                    net_num = float(np.mean((gp - COMM_RT) / deb))
                    denom = float(np.mean(hsrt / deb))
                    rows_d[lbl] = {
                        "n": int(len(sb)), "deb_p50": _r(np.median(deb), 0), "gr_p": _r(gr.mean() * 100, 2),
                        "comm_p": _r(np.mean(COMM_RT / deb) * 100, 2),
                        "spd025_p": _r(np.mean(0.25 * hsrt / deb) * 100, 2), "net025_p": _r(sb["ret_k025"].mean() * 100, 2),
                        "spd050_p": _r(np.mean(0.50 * hsrt / deb) * 100, 2), "net050_p": _r(sb["ret_k050"].mean() * 100, 2),
                        "spd100_p": _r(np.mean(1.00 * hsrt / deb) * 100, 2), "net100_p": _r(sb["ret_k100"].mean() * 100, 2),
                        "gr_u": _r(gp.mean(), 1), "spd025_u": _r((0.25 * hsrt).mean(), 1), "net025_u": _r(sb["pnl_k025"].mean(), 1),
                        "be_k": _r(net_num / denom if denom > 0 else float("nan"), 2),
                    }
                drag_out[qual_name][v] = rows_d

        feature_specs = {
            "combo_spd_pct": ([(0, 0.02), (0.02, 0.03), (0.03, 0.05), (0.05, 0.08), (0.08, 0.12), (0.12, 0.20), (0.20, 10.0)],
                              ["0-2%", "2-3%", "3-5%", "5-8%", "8-12%", "12-20%", "20%+"]),
            "spot_e": ([(5, 20), (20, 40), (40, 75), (75, 150), (150, 300), (300, 1e6)],
                       ["$5-20", "$20-40", "$40-75", "$75-150", "$150-300", "$300+"]),
            "iv_e": ([(0, 0.30), (0.30, 0.45), (0.45, 0.60), (0.60, 0.80), (0.80, 10.0)],
                     ["<30%", "30-45%", "45-60%", "60-80%", "80%+"]),
            "iv_rv_ratio": ([(0, 0.9), (0.9, 1.1), (1.1, 1.3), (1.3, 1.6), (1.6, 2.0), (2.0, 20.0)],
                            ["<0.9", "0.9-1.1", "1.1-1.3", "1.3-1.6", "1.6-2.0", "2.0+"]),
            "term_ratio": ([(0, 1.0), (1.0, 1.15), (1.15, 1.30), (1.30, 1.50), (1.50, 20.0)],
                           ["<1.0", "1.0-1.15", "1.15-1.3", "1.3-1.5", "1.5+"]),
        }
        cond = {}
        for v in ("straddle_monthly", "strangle_5pct_monthly"):
            base_all = df[df["vehicle"] == v]
            cond[v] = {}
            for col, (bins, labels) in feature_specs.items():
                cond[v][col] = {
                    "pooled": {lbl: self._compact_bin(base_all[(base_all[col] >= lo) & (base_all[col] < hi)])
                               for (lo, hi), lbl in zip(bins, labels)},
                    "by_year": {
                        str(yr): {
                            lbl: _r(base_all[(base_all["year"] == yr) & (base_all[col] >= lo) & (base_all[col] < hi)]["ret_k025"].mean() * 100, 2)
                            if not base_all[(base_all["year"] == yr) & (base_all[col] >= lo) & (base_all[col] < hi)].empty else None
                            for (lo, hi), lbl in zip(bins, labels)
                        } for yr in YEARS
                    },
                }
            sb500 = base_all[base_all["debit"] <= 500.0]
            cond[v]["combo_spd_le500"] = {lbl: self._compact_bin(sb500[(sb500["combo_spd_pct"] >= lo) & (sb500["combo_spd_pct"] < hi)])
                                          for (lo, hi), lbl in zip(*feature_specs["combo_spd_pct"])}

        sm_all, st_all = df[df["vehicle"] == "straddle_monthly"], df[df["vehicle"] == "strangle_5pct_monthly"]
        hists = {
            "sm_ret_k025": self._hist_data(sm_all["ret_k025"] * 100, [-100, -60, -40, -25, -15, -5, 5, 15, 25, 40, 60, 100, 150]),
            "sm_pnl_k025": self._hist_data(sm_all["pnl_k025"], [-2000, -1000, -500, -250, -100, 0, 100, 250, 500, 1000, 2000, 4000]),
            "sm_debit": self._hist_data(sm_all["debit"], [0, 100, 250, 500, 750, 1000, 1500, 2500, 5000, 10000]),
            "st_debit": self._hist_data(st_all["debit"], [0, 100, 250, 500, 750, 1000, 1500, 2500, 5000, 10000]),
            "sm_spd": self._hist_data(sm_all["combo_spd_pct"] * 100, [0, 1, 2, 3, 4, 5, 7, 10, 15, 20, 30, 50]),
            "sm_iv_e": self._hist_data(sm_all["iv_e"] * 100, [10, 25, 35, 45, 55, 65, 80, 100, 150]),
            "sm_iv_rv": self._hist_data(sm_all["iv_rv_ratio"], [0.5, 0.8, 1.0, 1.15, 1.3, 1.5, 1.8, 2.2, 3.0]),
            "sm_delta_iv": self._hist_data(sm_all["delta_iv"] * 100, [-20, -10, -5, 0, 5, 10, 15, 20, 30, 50]),
            "sm_delta_im": self._hist_data(sm_all["delta_imp_move"] * 100, [-10, -6, -4, -2, -1, 0, 1, 2, 4, 6]),
        }

        d50 = df[df["debit"] >= 50]
        def _sel(veh, spd, t100=False, max_deb=None):
            m = (d50["vehicle"] == veh) & (d50["combo_spd_pct"] <= spd)
            if t100:
                m = m & d50["is_top100"]
            if max_deb is not None:
                m = m & (d50["debit"] <= max_deb)
            return d50[m]

        port_specs = [
            ("SM_t100_spd5_c1", "straddle_monthly", 0.05, True, None, 1, 1.00),
            ("SM_t100_spd5_c2", "straddle_monthly", 0.05, True, None, 2, 0.50),
            ("SM_all_spd5_c2", "straddle_monthly", 0.05, False, None, 2, 0.50),
            ("SM_all_spd5_c3", "straddle_monthly", 0.05, False, None, 3, 0.35),
            ("SM_all_spd10_c2", "straddle_monthly", 0.10, False, None, 2, 0.50),
            ("SM_all_spd10_c3", "straddle_monthly", 0.10, False, None, 3, 0.35),
            ("SM_t100_spd3_c1", "straddle_monthly", 0.03, True, None, 1, 1.00),
            ("SF_all_spd10_c2", "straddle_front", 0.10, False, None, 2, 0.50),
            ("ST5m_all_spd10_c2", "strangle_5pct_monthly", 0.10, False, None, 2, 0.50),
            ("ST5m_all_spd10_c3", "strangle_5pct_monthly", 0.10, False, None, 3, 0.35),
            ("ST5m_all_spd5_c1", "strangle_5pct_monthly", 0.05, False, None, 1, 1.00),
            ("ST5m_all_spd5_c2", "strangle_5pct_monthly", 0.05, False, None, 2, 0.50),
            ("ST5m_all_spd5_c3", "strangle_5pct_monthly", 0.05, False, None, 3, 0.35),
            ("ST5m_all_spd5_le500_c2", "strangle_5pct_monthly", 0.05, False, 500.0, 2, 0.50),
            ("ST10m_all_spd10_c3", "strangle_10pct_monthly", 0.10, False, None, 3, 0.35),
            ("ST5f_all_spd10_c3", "strangle_5pct_front", 0.10, False, None, 3, 0.35),
        ]
        want_monthly = {"SM_t100_spd5_c1", "SM_all_spd5_c2", "SM_all_spd10_c2", "SM_t100_spd3_c1",
                        "ST5m_all_spd10_c2", "ST5m_all_spd5_c2", "ST5m_all_spd5_le500_c2", "ST10m_all_spd10_c3", "SF_all_spd10_c2"}
        port_1k, monthly_curves = [], {}
        for lbl, veh, spd, t100, mdeb, conc, frac in port_specs:
            sub_p = _sel(veh, spd, t100, mdeb)
            for k in (0.25, 0.50, 1.00):
                want_m = (k == 0.25 and lbl in want_monthly)
                res = self._run_portfolio_case(lbl, sub_p, k, 1000.0, conc, frac, t1_map,
                                               mc_seeds=200, do_boot=(k in (0.25, 0.50)), track_monthly=want_m)
                if want_m and "monthly" in res:
                    monthly_curves[lbl] = res.pop("monthly")
                port_1k.append(res)
                if k == 0.25 and lbl in ("SM_t100_spd3_c1", "SM_all_spd5_c2", "ST5m_all_spd5_c2", "ST5m_all_spd5_le500_c2", "ST5m_all_spd10_c2"):
                    bt = res.get("boot", {})
                    self.log(f"P1K {lbl:22s} end=${res['t_final']:.0f} dd={res['t_dd']}% n={res['t_taken']} "
                             f"mc50=${res['mc_p50']:.0f} bt_dd50={bt.get('p_dd50')}% l500={bt.get('p_lock500')}%")

        cap_tiers = (500, 1000, 2000, 3000, 5000, 10000, 25000, 50000)
        cap_defs = [
            ("SM_t100_spd3", _sel("straddle_monthly", 0.03, True)),
            ("SM_all_spd5", _sel("straddle_monthly", 0.05, False)),
            ("ST5m_all_spd5", _sel("strangle_5pct_monthly", 0.05, False)),
            ("ST5m_all_spd10", _sel("strangle_5pct_monthly", 0.10, False)),
        ]
        cap_sweep = {}
        for lbl, sub_c in cap_defs:
            cap_sweep[lbl] = []
            debs = sub_c["debit"].to_numpy(float) if not sub_c.empty else np.array([])
            for cap in cap_tiers:
                conc = min(5, max(1, int(cap // 1000)))
                frac = 1.0 if conc == 1 else min(0.50, max(0.20, 1.0 / conc))
                aff_pct = _r((debs <= frac * cap).mean() * 100, 1) if len(debs) else 0.0
                for k in (0.25, 0.50):
                    r = self._run_portfolio_case(f"{lbl}_${cap}", sub_c, k, float(cap), conc, frac, t1_map,
                                                 mc_seeds=50, do_boot=(k == 0.25), track_monthly=False)
                    r["aff_pct_slot"] = aff_pct
                    yr = r["t_yr"]
                    r["pnl_22_23"], r["pnl_24_25"] = _r(yr["2022"] + yr["2023"], 1), _r(yr["2024"] + yr["2025"], 1)
                    if "boot" in r:
                        b = r["boot"]
                        r["boot"] = {kk: b[kk] for kk in ("eq_p50", "dd_p95", "streak_p95", "p_dd50", "p_lock500")}
                    cap_sweep[lbl].append(r)

        cap_sweep_10pct = {}
        for lbl, sub_c in (("SM_t100_spd3", _sel("straddle_monthly", 0.03, True)), ("ST5m_all_spd5", _sel("strangle_5pct_monthly", 0.05, False))):
            cap_sweep_10pct[lbl] = []
            debs = sub_c["debit"].to_numpy(float) if not sub_c.empty else np.array([])
            for cap in (5000, 10000, 25000, 50000):
                aff_pct = _r((debs <= 0.10 * cap).mean() * 100, 1) if len(debs) else 0.0
                for k in (0.25, 0.50):
                    r = self._run_portfolio_case(f"{lbl}_10p_${cap}", sub_c, k, float(cap), 5, 0.10, t1_map,
                                                 mc_seeds=50, do_boot=(k == 0.25), track_monthly=False)
                    r["aff_pct_slot"] = aff_pct
                    yr = r["t_yr"]
                    r["pnl_22_23"], r["pnl_24_25"] = _r(yr["2022"] + yr["2023"], 1), _r(yr["2024"] + yr["2025"], 1)
                    if "boot" in r:
                        b = r["boot"]
                        r["boot"] = {kk: b[kk] for kk in ("eq_p50", "dd_p95", "streak_p95", "p_dd50", "p_lock500")}
                    cap_sweep_10pct[lbl].append(r)

        b4y_packed = {
            rn: {"pooled": b["pooled"], "by_year": _pack_map(b["by_year"])}
            for rn, b in baseline_4yr.items()
        }
        db_packed = {}
        for u_k, u_v in debit_bins_out.items():
            db_packed[u_k] = {}
            for v_k, v_d in u_v.items():
                ent = {"pooled": _pack_map(v_d["pooled"])}
                if "by_year" in v_d:
                    ent["by_year"] = {yr_k: _pack_map(yr_m) for yr_k, yr_m in v_d["by_year"].items()}
                db_packed[u_k][v_k] = ent
        drag_packed = {q_k: {v_k: _pack_map(v_m) for v_k, v_m in q_v.items()} for q_k, q_v in drag_out.items()}
        cond_packed = {}
        for v_k, v_d in cond.items():
            cond_packed[v_k] = {}
            for f_k, f_d in v_d.items():
                if f_k == "combo_spd_le500":
                    cond_packed[v_k][f_k] = _pack_map(f_d)
                else:
                    cond_packed[v_k][f_k] = {"pooled": _pack_map(f_d["pooled"]), "by_year": f_d["by_year"]}

        payload = {
            "meta": {"years": list(YEARS), "total_rows": int(len(df)), "lt50_debit": n_lt50, "comm_rt": COMM_RT, "fb_meta_overlap_2022": fb_meta_ov},
            "funnels": funnels, "baseline_4yr": b4y_packed, "afford": afford,
            "debit_bins": db_packed, "drag": drag_packed, "cond": cond_packed, "hists": hists,
            "port_1k": _pack_list([_flat_dict(r) for r in port_1k]),
            "monthly_curves": monthly_curves,
            "cap_sweep": {k: _pack_list([_flat_dict(r) for r in v]) for k, v in cap_sweep.items()},
            "cap_sweep_10pct": {k: _pack_list([_flat_dict(r) for r in v]) for k, v in cap_sweep_10pct.items()},
        }
        raw_json = json.dumps(payload, separators=(",", ":"))
        chunk_sz = 950
        n_chunks = (len(raw_json) + chunk_sz - 1) // chunk_sz
        self.log(f"SUMMARY_JSON_BEGIN len={len(raw_json)} chunks={n_chunks}")
        for i in range(n_chunks):
            self.log(f"SUMMARY_JSON_CHUNK:{i}:{raw_json[i * chunk_sz:(i + 1) * chunk_sz]}")
        self.log("SUMMARY_JSON_END")
