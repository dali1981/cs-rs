"""Small-Account ($1,000) Pre-Earnings Symmetric Butterfly Study (QC Cloud).

Pure OPRA mid-to-mid primary research across FY2022-FY2025 (W10, exact BMO/AMC T_last,
same universe tiers as the straddle study, brand-new ObjectStore prefix pre_earnings_bfly_1k).
Fees ($0.65/contract-side = $5.20 RT for 4 contracts) and real OPRA spreads (k=0.25/0.50/1.00)
are reported in a separate Fee & Spread Reference section, not baked into primary mid results.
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
OS_PREFIX = "pre_earnings_bfly_1k"

ENTRY_DAYS_BEFORE = 10
ENTRY_TIME = (15, 45)
EXIT_TIME = (15, 45)
MIN_PRICE = 5.0
MIN_FRONT_MAX_DTE = 35
MIN_MONTHLY_DTE, MAX_MONTHLY_DTE = 25, 65
MIN_EXIT_DTE = 1
MAX_RANK101_300_EVENTS = 260
COMM_RT = 8 * 0.65  # 4 contracts x 2 sides = $5.20 (reference only)
RATE = 0.05

VEHICLES = (
    "long_ib_5pct_monthly",
    "long_ib_10pct_monthly",
    "long_ib_5pct_front",
    "long_cfly_5pct_monthly",
    "long_cfly_10pct_monthly",
    "long_cfly_5pct_front",
)

CSV_COLS = [
    "year", "quarter", "symbol", "ed", "rt", "entry_date", "exit_date",
    "universe_tier", "dvol_rank", "avg_dvol", "vehicle", "expiry_kind",
    "expiry_date", "dte_entry", "dte_exit", "spot_e", "spot_x",
    "k_atm", "k_lo", "k_hi", "wing_w", "wing_pct", "debit", "exit_val",
    "max_leg_spd_pct", "combo_spd_usd", "combo_spd_pct",
    "combo_hs_e", "combo_hs_x", "combo_hs_rt", "leg_hs_e_cents",
    "iv_e", "iv_x", "rv_20d", "iv_rv_ratio", "term_ratio", "delta_iv",
    "delta_imp_move", "delta_pnl", "gamma_pnl", "theta_pnl", "vega_pnl",
    "unexp_pnl", "gross_pnl", "gross_ret",
]

DEBIT_BINS = [(0, 100), (100, 250), (250, 500), (500, 1000), (1000, 1e9)]
DEBIT_LABELS = ["$0-100", "$100-250", "$250-500", "$500-1k", "$1k+"]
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
    return round(fv, digits) if math.isfinite(fv) else None


def _pack_list(items):
    if not items:
        return []
    cols, seen = [], set()
    for d in items:
        for k in d:
            if k not in seen:
                seen.add(k)
                cols.append(k)
    return {"_t": "list", "c": cols, "r": [[d.get(k) for k in cols] for d in items]}


def _pack_map(mp):
    if not mp:
        return {}
    cols, seen = [], set()
    for d in mp.values():
        if isinstance(d, dict):
            for k in d:
                if k not in seen:
                    seen.add(k)
                    cols.append(k)
    return {"_t": "map", "c": cols, "r": {lbl: [d.get(k) for k in cols] for lbl, d in mp.items()}}


def _flat(d):
    out = {}
    for k, v in d.items():
        if isinstance(v, dict):
            for kk, vv in v.items():
                out[f"{k}.{kk}"] = vv
        else:
            out[k] = v
    return out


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
    if int(ok.sum()) < 3:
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


class ButterflyPreEarningsStudy(QCAlgorithm):
    def initialize(self):
        self.mode = MODE
        self.study_year = STUDY_YEAR
        if self.mode == "collect":
            self.set_start_date(self.study_year, 1, 1)
            self.set_end_date(self.study_year, 12, 31)
            self.set_cash(100000)
            self.spy = self.add_equity("SPY", Resolution.DAILY).symbol
            self.dv_sum, self.dv_cnt, self.px_samples, self.eodhd_map = {}, {}, {}, {}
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
                px, dv = float(f.price), float(f.dollar_volume)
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
        ys, ye = date(self.study_year, 1, 1), date(self.study_year, 12, 31)
        for it in items:
            tk = it.symbol.value.upper()
            rd = it.report_date.date()
            if ys <= rd <= ye:
                rt = str(it.report_time).upper() if it.report_time is not None else "UNKNOWN"
                key = (tk, rd)
                if key not in self.eodhd_map or self.eodhd_map[key] == "UNKNOWN":
                    self.eodhd_map[key] = "AMC" if "AFTER" in rt else ("BMO" if "BEFORE" in rt else "UNKNOWN")
        return []

    def _shift(self, days, anchor, offset):
        t = bisect.bisect_left(days, anchor) + offset
        return days[t] if 0 <= t < len(days) else None

    def _exit_date_bmo_amc(self, days, day_set, ed, rt):
        return ed if (rt == "AMC" and ed in day_set) else self._shift(days, ed, -1)

    def _t_yr(self, dt, exp):
        return max((datetime(exp.year, exp.month, exp.day, 16, 0) - dt).total_seconds(), 0.0) / (365.0 * 86400.0)

    def _daily_series(self, sym, mode):
        df = self.history(TradeBar, sym, datetime(self.study_year - 1, 11, 15),
                          datetime(self.study_year, 12, 31), Resolution.DAILY, data_normalization_mode=mode)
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
                out[sym_val] = (bar_dt, bid, ask, bool(np.isfinite(bid) and np.isfinite(ask) and bid > 0.0 and ask > bid))
        return out

    def on_end_of_algorithm(self):
        if self.mode == "collect":
            self._run_collect()
        else:
            self._run_analyze()

    def _pick_sym_wing(self, c_map, p_map, k_atm, spot_e, target_pct):
        valid_ws = []
        max_w = 0.25 * spot_e
        for kc in c_map:
            if kc > k_atm:
                w = round(kc - k_atm, 4)
                k_lo = round(k_atm - w, 4)
                if 0 < w <= max_w and k_lo in p_map and k_lo in c_map:
                    valid_ws.append((w, k_lo, kc))
        if not valid_ws:
            return None
        target = target_pct * spot_e
        return min(valid_ws, key=lambda t: abs(t[0] - target))

    def _run_collect(self):
        yr = self.study_year
        spy_hist = self.history(self.spy, datetime(yr - 1, 11, 15), datetime(yr, 12, 31), Resolution.DAILY)
        days = sorted({pd.Timestamp(ts).date() for ts in spy_hist.index.get_level_values(-1)})
        day_set = set(days)

        ranked = []
        for tk in {t for t, _ in self.eodhd_map}:
            cnt, pxs = self.dv_cnt.get(tk, 0), self.px_samples.get(tk)
            if cnt >= 20 and pxs:
                ranked.append((self.dv_sum[tk] / cnt, tk, float(np.median(pxs))))
        ranked.sort(reverse=True)

        ticker_meta = {}
        for idx, (avg_dvol, tk, med_px) in enumerate(ranked):
            rk = idx + 1
            if rk <= 100 and med_px >= 15.0:
                ticker_meta[tk] = ("top100_px15", rk, avg_dvol, med_px)
            elif rk <= 100 and 5.0 <= med_px < 15.0:
                ticker_meta[tk] = ("top100_lowpx", rk, avg_dvol, med_px)
            elif 101 <= rk <= 300 and 5.0 <= med_px <= 60.0:
                ticker_meta[tk] = ("rank101_300_lowpx", rk, avg_dvol, med_px)

        y_min_en, y_max_ex = date(yr, 1, 2), date(yr, 12, 31)
        tier_ev = {"top100_px15": [], "top100_lowpx": [], "rank101_300_lowpx": []}
        for (tk, ed), rt in sorted(self.eodhd_map.items(), key=lambda x: (x[0][1], x[0][0])):
            meta = ticker_meta.get(tk)
            if meta is None:
                continue
            ex_d = self._exit_date_bmo_amc(days, day_set, ed, rt)
            en_d = self._shift(days, ex_d, -ENTRY_DAYS_BEFORE) if ex_d else None
            if ex_d and en_d and en_d >= y_min_en and ex_d <= y_max_ex:
                tier_ev[meta[0]].append((tk, ed, rt, en_d, ex_d, meta[0], meta[1], meta[2]))

        r101_all = len(tier_ev["rank101_300_lowpx"])
        if r101_all > MAX_RANK101_300_EVENTS:
            idxs = np.linspace(0, r101_all - 1, MAX_RANK101_300_EVENTS, dtype=int)
            tier_ev["rank101_300_lowpx"] = [tier_ev["rank101_300_lowpx"][i] for i in idxs]

        events = sorted(tier_ev["top100_px15"] + tier_ev["top100_lowpx"] + tier_ev["rank101_300_lowpx"], key=lambda x: (x[1], x[0]))
        skips = {"no_daily": 0, "corp_action": 0, "no_chain": 0, "no_expiry": 0, "err": 0}
        no_wing = {v: 0 for v in VEHICLES}
        inv_q = {v: 0 for v in VEHICLES}
        arb_v = {v: 0 for v in VEHICLES}
        ok_v = {v: 0 for v in VEHICLES}
        q_ev_cnt = {}
        eq_sym_c, eq_raw_c, eq_adj_c, rows = {}, {}, {}, []

        for tk, ed, rt, en_d, ex_d, tier, rank, avg_dvol in events:
            qtr = f"{ed.year}Q{(ed.month - 1) // 3 + 1}"
            q_ev_cnt[qtr] = q_ev_cnt.get(qtr, 0) + 1
            added = []
            try:
                if tk not in eq_sym_c:
                    eq = self.add_equity(tk, Resolution.MINUTE, data_normalization_mode=DataNormalizationMode.RAW)
                    eq.set_data_normalization_mode(DataNormalizationMode.RAW)
                    eq_sym_c[tk] = eq.symbol
                    eq_raw_c[tk] = self._daily_series(eq.symbol, DataNormalizationMode.RAW)
                    eq_adj_c[tk] = self._daily_series(eq.symbol, DataNormalizationMode.ADJUSTED)
                eq_sym, raw_map, adj_map = eq_sym_c[tk], eq_raw_c[tk], eq_adj_c[tk]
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
                    by_exp.setdefault(exp, {"C": {}, "P": {}})[r_str][round(float(s.id.strike_price), 4)] = s
                exps = sorted(by_exp)
                f_exp = next((e for e in exps if e > ed and (e - ex_d).days >= MIN_EXIT_DTE and (e - en_d).days <= MIN_FRONT_MAX_DTE), None)
                m_exp = next((e for e in exps if (f_exp is None or e > f_exp) and MIN_MONTHLY_DTE <= (e - en_d).days <= MAX_MONTHLY_DTE), None)
                if f_exp is None and m_exp is None:
                    skips["no_expiry"] += 1
                    continue

                specs = {}  # vname -> (ek, exp, k_atm, k_lo, k_hi, w, [(sym, side, right, strike), ...])
                atm_pair = {}  # ek -> (exp, k_atm, c_sym, p_sym)

                def _add_exp(ek, exp, pct_targets):
                    if exp is None:
                        for p_lbl in pct_targets:
                            no_wing[f"long_ib_{p_lbl}_{ek}"] += 1
                            no_wing[f"long_cfly_{p_lbl}_{ek}"] += 1
                        return
                    cm, pm = by_exp[exp]["C"], by_exp[exp]["P"]
                    both = sorted(set(cm) & set(pm))
                    if not both:
                        for p_lbl in pct_targets:
                            no_wing[f"long_ib_{p_lbl}_{ek}"] += 1
                            no_wing[f"long_cfly_{p_lbl}_{ek}"] += 1
                        return
                    k_atm = min(both, key=lambda k: abs(k - spot_e))
                    atm_pair[ek] = (exp, k_atm, cm[k_atm], pm[k_atm])
                    for p_lbl, pct in pct_targets.items():
                        got = self._pick_sym_wing(cm, pm, k_atm, spot_e, pct)
                        if got is None:
                            no_wing[f"long_ib_{p_lbl}_{ek}"] += 1
                            no_wing[f"long_cfly_{p_lbl}_{ek}"] += 1
                            continue
                        w, k_lo, k_hi = got
                        specs[f"long_ib_{p_lbl}_{ek}"] = (
                            ek, exp, k_atm, k_lo, k_hi, w,
                            [(cm[k_atm], 1, "C", k_atm), (pm[k_atm], 1, "P", k_atm),
                             (pm[k_lo], -1, "P", k_lo), (cm[k_hi], -1, "C", k_hi)],
                        )
                        specs[f"long_cfly_{p_lbl}_{ek}"] = (
                            ek, exp, k_atm, k_lo, k_hi, w,
                            [(cm[k_lo], 1, "C", k_lo), (cm[k_atm], -2, "C", k_atm), (cm[k_hi], 1, "C", k_hi)],
                        )

                _add_exp("monthly", m_exp, {"5pct": 0.05, "10pct": 0.10})
                _add_exp("front", f_exp, {"5pct": 0.05})
                if not specs:
                    continue

                uniq_d = {}
                for _, _, _, _, _, _, legs in specs.values():
                    for sym, _, _, _ in legs:
                        uniq_d[sym.value] = sym
                for _, _, cs, ps in atm_pair.values():
                    uniq_d[cs.value] = cs
                    uniq_d[ps.value] = ps
                uniq_syms = list(uniq_d.values())
                for s in uniq_syms:
                    self.add_option_contract(s, Resolution.MINUTE)
                    added.append(s)

                qe_map = self._fetch_quotes(uniq_syms, en_dt)
                qx_map = self._fetch_quotes(uniq_syms, ex_dt)
                rv20 = self._rv_20d(adj_map, days, en_d)

                # Event ATM IV features (monthly primary, front for term ratio)
                atm_iv_e, atm_iv_x, atm_dim = {}, {}, {}
                for ek, (exp, ka, cs, ps) in atm_pair.items():
                    if cs.value in qe_map and qe_map[cs.value][3] and ps.value in qe_map and qe_map[ps.value][3]:
                        te = self._t_yr(en_dt, exp)
                        mc_e = 0.5 * (qe_map[cs.value][1] + qe_map[cs.value][2])
                        mp_e = 0.5 * (qe_map[ps.value][1] + qe_map[ps.value][2])
                        ev = [v for v in (bs_iv(mc_e, spot_e, ka, te, RATE, "C"), bs_iv(mp_e, spot_e, ka, te, RATE, "P")) if v is not None]
                        if ev:
                            atm_iv_e[ek] = float(np.mean(ev))
                        if cs.value in qx_map and qx_map[cs.value][3] and ps.value in qx_map and qx_map[ps.value][3]:
                            tx = self._t_yr(ex_dt, exp)
                            mc_x = 0.5 * (qx_map[cs.value][1] + qx_map[cs.value][2])
                            mp_x = 0.5 * (qx_map[ps.value][1] + qx_map[ps.value][2])
                            xv = [v for v in (bs_iv(mc_x, spot_x, ka, tx, RATE, "C"), bs_iv(mp_x, spot_x, ka, tx, RATE, "P")) if v is not None]
                            if xv:
                                atm_iv_x[ek] = float(np.mean(xv))
                                if ek in atm_iv_e and te > 0 and tx > 0:
                                    atm_dim[ek] = atm_iv_x[ek] * math.sqrt(tx) - atm_iv_e[ek] * math.sqrt(te)

                term_ratio = (
                    atm_iv_e["front"] / atm_iv_e["monthly"]
                    if ("front" in atm_iv_e and "monthly" in atm_iv_e and atm_iv_e["monthly"] > 0)
                    else float("nan")
                )

                for vname, (ek, exp, k_atm, k_lo, k_hi, w, legs) in specs.items():
                    if not all(
                        sym.value in qe_map and qe_map[sym.value][3] and sym.value in qx_map and qx_map[sym.value][3]
                        for sym, _, _, _ in legs
                    ):
                        inv_q[vname] += 1
                        continue
                    debit = exit_val = 0.0
                    spd_e_sum = spd_x_sum = 0.0
                    max_leg_spd = 0.0
                    for sym, side, _, _ in legs:
                        qe, qx = qe_map[sym.value], qx_map[sym.value]
                        me, mx = 0.5 * (qe[1] + qe[2]), 0.5 * (qx[1] + qx[2])
                        se, sx = qe[2] - qe[1], qx[2] - qx[1]
                        debit += 100.0 * side * me
                        exit_val += 100.0 * side * mx
                        spd_e_sum += abs(side) * se
                        spd_x_sum += abs(side) * sx
                        max_leg_spd = max(max_leg_spd, se / me)

                    wing_usd = 100.0 * w
                    if debit <= 0.0 or debit >= wing_usd or exit_val < 0.0 or exit_val > wing_usd:
                        arb_v[vname] += 1
                        continue

                    gross_pnl = exit_val - debit
                    combo_spd_usd = 100.0 * spd_e_sum
                    combo_hs_e, combo_hs_x = 50.0 * spd_e_sum, 50.0 * spd_x_sum
                    leg_hs_e_cents = 100.0 * 0.5 * spd_e_sum / 4.0

                    te, tx = self._t_yr(en_dt, exp), self._t_yr(ex_dt, exp)
                    ds = spot_x - spot_e
                    d_p = g_p = th_p = v_p = 0.0
                    g_ok = True
                    for sym, side, r_s, k_s in legs:
                        me = 0.5 * (qe_map[sym.value][1] + qe_map[sym.value][2])
                        mx = 0.5 * (qx_map[sym.value][1] + qx_map[sym.value][2])
                        iv0, iv1 = bs_iv(me, spot_e, k_s, te, RATE, r_s), bs_iv(mx, spot_x, k_s, tx, RATE, r_s)
                        if iv0 is None or iv1 is None:
                            g_ok = False
                            break
                        dl, gm, th, vg = bs_greeks(spot_e, k_s, te, iv0, RATE, r_s)
                        d_p += side * 100.0 * dl * ds
                        g_p += side * 50.0 * gm * ds * ds
                        th_p += side * 100.0 * th * dt_days
                        v_p += side * 100.0 * vg * (iv1 - iv0) * 100.0
                    if not g_ok:
                        d_p = g_p = th_p = v_p = float("nan")

                    iv_e = atm_iv_e.get(ek, float("nan"))
                    iv_x = atm_iv_x.get(ek, float("nan"))
                    d_iv = (iv_x - iv_e) if (np.isfinite(iv_e) and np.isfinite(iv_x)) else float("nan")
                    d_im = atm_dim.get(ek, float("nan"))

                    ok_v[vname] += 1
                    rows.append({
                        "year": yr, "quarter": qtr, "symbol": tk, "ed": str(ed), "rt": rt,
                        "entry_date": str(en_d), "exit_date": str(ex_d),
                        "universe_tier": tier, "dvol_rank": rank, "avg_dvol": round(avg_dvol, 0),
                        "vehicle": vname, "expiry_kind": ek, "expiry_date": str(exp),
                        "dte_entry": (exp - en_d).days, "dte_exit": (exp - ex_d).days,
                        "spot_e": _r(spot_e, 4), "spot_x": _r(spot_x, 4),
                        "k_atm": _r(k_atm, 4), "k_lo": _r(k_lo, 4), "k_hi": _r(k_hi, 4),
                        "wing_w": _r(w, 4), "wing_pct": _r(w / spot_e, 5),
                        "debit": _r(debit, 2), "exit_val": _r(exit_val, 2),
                        "max_leg_spd_pct": _r(max_leg_spd, 5),
                        "combo_spd_usd": _r(combo_spd_usd, 2),
                        "combo_spd_pct": _r(combo_spd_usd / debit, 5),
                        "combo_hs_e": _r(combo_hs_e, 2), "combo_hs_x": _r(combo_hs_x, 2),
                        "combo_hs_rt": _r(combo_hs_e + combo_hs_x, 2),
                        "leg_hs_e_cents": _r(leg_hs_e_cents, 3),
                        "iv_e": _r(iv_e, 5), "iv_x": _r(iv_x, 5), "rv_20d": _r(rv20, 5),
                        "iv_rv_ratio": _r(iv_e / rv20, 4) if (np.isfinite(iv_e) and np.isfinite(rv20) and rv20 > 0) else None,
                        "term_ratio": _r(term_ratio, 4),
                        "delta_iv": _r(d_iv, 5), "delta_imp_move": _r(d_im, 5),
                        "delta_pnl": _r(d_p, 2), "gamma_pnl": _r(g_p, 2),
                        "theta_pnl": _r(th_p, 2), "vega_pnl": _r(v_p, 2),
                        "unexp_pnl": _r(gross_pnl - (d_p + g_p + th_p + v_p), 2) if g_ok else None,
                        "gross_pnl": _r(gross_pnl, 2), "gross_ret": _r(gross_pnl / debit, 5),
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
        saved_csv = self.object_store.save(f"{OS_PREFIX}/trades_{yr}.csv", csv_str)
        funnel = {
            "year": yr, "eodhd_all": len(self.eodhd_map), "ranked_tickers": len(ranked),
            "tier_tickers": {t: sum(1 for v in ticker_meta.values() if v[0] == t)
                             for t in ("top100_px15", "top100_lowpx", "rank101_300_lowpx")},
            "tier_events_sampled": {t: len(tier_ev[t]) for t in tier_ev},
            "total_events": len(events), "quarterly_events": dict(sorted(q_ev_cnt.items())),
            "skips": skips, "no_wing_by_vehicle": no_wing,
            "invalid_quote_by_vehicle": inv_q, "static_arb_by_vehicle": arb_v,
            "valid_rows_by_vehicle": ok_v, "total_rows": len(df),
            "csv_bytes": len(csv_str.encode("utf-8")), "saved_csv": bool(saved_csv),
        }
        saved_f = self.object_store.save(f"{OS_PREFIX}/funnel_{yr}.json", json.dumps(funnel, separators=(",", ":")))
        self.log(f"BFLY_COL{yr} csv={saved_csv} f={saved_f} rows={len(df)} B={funnel['csv_bytes']} ev={len(events)} q={funnel['quarterly_events']}")
        self.log(f"BFLY_COL{yr} skips={skips} no_wing={no_wing}")
        self.log(f"BFLY_COL{yr} inv_q={inv_q} arb={arb_v} ok={ok_v}")

    # ---------------- ANALYZE (PURE MID PRIMARY; FEES SEPARATE) ----------------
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
        return t1_map

    def _mid_stats(self, sub, greeks=False):
        if sub.empty:
            return {"n": 0}
        mr = sub["gross_ret"].to_numpy(float)
        mp = sub["gross_pnl"].to_numpy(float)
        deb = sub["debit"].to_numpy(float)
        ex3 = float(np.sort(mr)[::-1][3:].mean()) if len(mr) > 3 else float("nan")
        out = {
            "n": int(len(sub)), "deb_p50": _r(np.median(deb), 0),
            "wing_p50": _r(sub["wing_w"].median() * 100, 0),
            "spd_p50": _r(sub["combo_spd_pct"].median() * 100, 1),
            "mid": _r(mr.mean() * 100, 2), "p50": _r(np.median(mr) * 100, 2),
            "p10": _r(np.quantile(mr, 0.10) * 100, 1), "p25": _r(np.quantile(mr, 0.25) * 100, 1),
            "p75": _r(np.quantile(mr, 0.75) * 100, 1), "p90": _r(np.quantile(mr, 0.90) * 100, 1),
            "win": _r((mr > 0).mean() * 100, 1), "ex3": _r(ex3 * 100, 2),
            "pnl": _r(mp.mean(), 1), "t_cl": _r(clustered_t(mr, sub["entry_date"], sub["exit_date"]), 2),
        }
        if greeks:
            g = sub.dropna(subset=["vega_pnl"])
            if not g.empty:
                out["v_pnl"] = _r(g["vega_pnl"].mean(), 1)
                out["th_pnl"] = _r(g["theta_pnl"].mean(), 1)
                out["g_pnl"] = _r(g["gamma_pnl"].mean(), 1)
        return out

    def _compact_mid(self, sub):
        if sub.empty:
            return {"n": 0}
        mr = sub["gross_ret"].to_numpy(float)
        return {
            "n": int(len(sub)), "mid": _r(mr.mean() * 100, 2),
            "p25": _r(np.quantile(mr, 0.25) * 100, 1), "p50": _r(np.median(mr) * 100, 1),
            "p75": _r(np.quantile(mr, 0.75) * 100, 1), "win": _r((mr > 0).mean() * 100, 1),
            "spd": _r(sub["combo_spd_pct"].median() * 100, 1), "deb": _r(sub["debit"].median(), 0),
        }

    def _prep_mid_trades(self, sub, t1_map, ref_comm_rt=0.0):
        if sub.empty:
            return {}, []
        deb = sub["debit"].to_numpy(float)
        exv = sub["exit_val"].to_numpy(float)
        spd = sub["combo_spd_pct"].to_numpy(float)
        rk = sub["dvol_rank"].to_numpy(int)
        en, ex = sub["entry_date"].tolist(), sub["exit_date"].tolist()
        half_c = 0.5 * ref_comm_rt
        by_en, dset = {}, set()
        for i in range(len(sub)):
            ec = deb[i] + half_c
            xp = max(0.0, exv[i] - half_c)
            sd = t1_map.get(ex[i], ex[i])
            by_en.setdefault(en[i], []).append((ec, xp, ex[i], sd, spd[i], rk[i]))
            dset.update((en[i], ex[i], sd))
        return by_en, sorted(dset)

    def _sim_once(self, by_en, active_dates, start_cap, max_conc, max_pos_frac, mode, rng=None, track_monthly=False):
        settled, pending, open_pos = float(start_cap), {}, []
        taken = miss_cash = miss_slot = cur_st = worst_st = conc_sum = peak_conc = 0
        yr_pnl = {"2022": 0.0, "2023": 0.0, "2024": 0.0, "2025": 0.0}
        peak_eq, max_dd = float(start_cap), 0.0
        hit_dd50 = hit_l500 = False
        monthly = {}
        for d in active_dates:
            if d in pending:
                settled += pending.pop(d)
            if open_pos:
                still = []
                for ex_d, qty, ec, xp, sd, pnl in open_pos:
                    if ex_d == d:
                        pending[sd] = pending.get(sd, 0.0) + qty * xp
                        if ex_d[:4] in yr_pnl:
                            yr_pnl[ex_d[:4]] += pnl
                        if pnl < 0:
                            cur_st += 1
                            worst_st = max(worst_st, cur_st)
                        else:
                            cur_st = 0
                    else:
                        still.append((ex_d, qty, ec, xp, sd, pnl))
                open_pos = still
            cands = by_en.get(d)
            if cands and len(open_pos) < max_conc:
                if mode == "tightest":
                    order = sorted(cands, key=lambda t: (t[4], t[5]))
                elif mode == "dvol":
                    order = sorted(cands, key=lambda t: (t[5], t[4]))
                else:
                    order = list(cands)
                    rng.shuffle(order)
                for ec, xp, ex_d, sd, _, _ in order:
                    if len(open_pos) >= max_conc:
                        miss_slot += 1
                        continue
                    eq_now = settled + sum(pending.values()) + sum(p[1] * p[2] for p in open_pos)
                    budget = min(settled, max_pos_frac * eq_now)
                    if ec <= budget:
                        qty = int(budget // ec) if start_cap > 1000.0 else 1
                        if qty < 1 or qty * ec > settled:
                            miss_cash += 1
                            continue
                        settled -= qty * ec
                        open_pos.append((ex_d, qty, ec, xp, sd, qty * (xp - ec)))
                        taken += 1
                    else:
                        miss_cash += 1
            elif cands:
                miss_slot += len(cands)
            conc_sum += len(open_pos)
            peak_conc = max(peak_conc, len(open_pos))
            eq_now = settled + sum(pending.values()) + sum(p[1] * p[2] for p in open_pos)
            if eq_now > peak_eq:
                peak_eq = eq_now
            dd = (peak_eq - eq_now) / peak_eq if peak_eq > 0 else 0.0
            if dd > max_dd:
                max_dd = dd
            if dd >= 0.50:
                hit_dd50 = True
            if eq_now < 500.0:
                hit_l500 = True
            if track_monthly:
                monthly[d[:7]] = round(eq_now, 1)
        final_eq = settled + sum(pending.values()) + sum(p[1] * p[3] for p in open_pos)
        if final_eq < peak_eq and peak_eq > 0:
            max_dd = max(max_dd, (peak_eq - final_eq) / peak_eq)
        out = {
            "final_eq": final_eq, "max_dd": max_dd, "worst_st": worst_st,
            "taken": taken, "miss_cash": miss_cash, "miss_slot": miss_slot,
            "yr_pnl": yr_pnl, "hit_dd50": hit_dd50, "hit_l500": hit_l500,
        }
        if track_monthly:
            out["monthly"] = monthly
        return out

    def _weekly_boot_mid(self, sub, start_cap, max_conc, max_pos_frac, n_trials=1000, seed=42):
        if sub.empty or len(sub) < 10:
            return {}
        deb = sub["debit"].to_numpy(float)
        gp = sub["gross_pnl"].to_numpy(float)
        en = pd.to_datetime(sub["entry_date"])
        wk_ids = (en.dt.isocalendar().year.astype(str) + "-W" + en.dt.isocalendar().week.astype(str).str.zfill(2)).tolist()
        wk_map = {}
        for i, wk in enumerate(wk_ids):
            wk_map.setdefault(wk, []).append((deb[i], gp[i]))
        wk_list = list(wk_map.values())
        n_wks = len(wk_list)
        if n_wks < 5:
            return {}
        slen, rng = min(n_wks, 200), random.Random(seed)
        finals, mdds, sts = [], [], []
        dd50 = l500 = 0
        for _ in range(n_trials):
            eq = pk = float(start_cap)
            mdd = 0.0
            st = wst = 0
            h50 = h500 = False
            for _w in range(slen):
                cap_w, tw = eq, 0
                for ec, pnl1 in wk_list[rng.randrange(n_wks)]:
                    if tw >= max_conc:
                        break
                    budget = min(cap_w, max_pos_frac * eq)
                    if ec <= budget:
                        qty = int(budget // ec) if start_cap > 1000.0 else 1
                        if qty >= 1 and qty * ec <= cap_w:
                            cap_w -= qty * ec
                            pnl = qty * pnl1
                            eq += pnl
                            tw += 1
                            st = (st + 1) if pnl < 0 else 0
                            if st > wst:
                                wst = st
                if eq > pk:
                    pk = eq
                dd = (pk - eq) / pk if pk > 0 else 1.0
                if dd > mdd:
                    mdd = dd
                if dd >= 0.50:
                    h50 = True
                if eq < 500.0:
                    h500 = True
            finals.append(eq)
            mdds.append(mdd)
            sts.append(wst)
            dd50 += int(h50)
            l500 += int(h500)
        fa, ma, sa = np.asarray(finals), np.asarray(mdds), np.asarray(sts)
        return {
            "eq_p10": _r(np.quantile(fa, 0.10), 0), "eq_p50": _r(np.median(fa), 0),
            "eq_p90": _r(np.quantile(fa, 0.90), 0), "dd_p95": _r(np.quantile(ma, 0.95) * 100, 1),
            "st_p95": int(np.quantile(sa, 0.95)),
            "p_dd50": _r(dd50 / n_trials * 100, 1), "p_l500": _r(l500 / n_trials * 100, 1),
        }

    def _run_port(self, label, sub, start_cap, max_conc, max_pos_frac, t1_map, mc_seeds=200, do_boot=True, track_m=False):
        by_en, dates = self._prep_mid_trades(sub, t1_map, 0.0)
        if not dates:
            return {"label": label, "n_pool": 0}
        rt = self._sim_once(by_en, dates, start_cap, max_conc, max_pos_frac, "tightest", track_monthly=track_m)
        # Separate fee-only reference pass (NOT used for primary mid metrics)
        by_en_ref, dates_ref = self._prep_mid_trades(sub, t1_map, COMM_RT)
        r_ref = self._sim_once(by_en_ref, dates_ref, start_cap, max_conc, max_pos_frac, "tightest", track_monthly=False)
        mc_eq, mc_dd = [], []
        for sd in range(mc_seeds):
            rm = self._sim_once(by_en, dates, start_cap, max_conc, max_pos_frac, "random", rng=random.Random(2000 + sd))
            mc_eq.append(rm["final_eq"])
            mc_dd.append(rm["max_dd"])
        cagr = ((max(rt["final_eq"], 1.0) / start_cap) ** 0.25 - 1.0) * 100.0
        out = {
            "label": label, "cap": start_cap, "conc": max_conc, "frac": _r(max_pos_frac, 2),
            "n_pool": int(len(sub)), "t_final": _r(rt["final_eq"], 1),
            "t_ann": _r((rt["final_eq"] - start_cap) / 4.0, 1), "t_cagr": _r(cagr, 2),
            "t_dd": _r(rt["max_dd"] * 100, 1), "t_st": rt["worst_st"],
            "t_taken": rt["taken"], "t_miss_c": rt["miss_cash"], "t_miss_s": rt["miss_slot"],
            "t_yr": {y: _r(v, 1) for y, v in rt["yr_pnl"].items()},
            "mc_p10": _r(np.quantile(mc_eq, 0.10), 0), "mc_p50": _r(np.median(mc_eq), 0),
            "mc_p90": _r(np.quantile(mc_eq, 0.90), 0),
            "ref_comm": _r(r_ref["taken"] * COMM_RT, 0), "ref_end_c": _r(r_ref["final_eq"], 1),
        }
        if do_boot:
            out["boot"] = self._weekly_boot_mid(sub, start_cap, max_conc, max_pos_frac, n_trials=1000)
        if track_m:
            out["monthly"] = rt["monthly"]
        return out

    def _run_analyze(self):
        t1_map = self._build_t1_map()
        dfs, funnels = [], {}
        for yr in YEARS:
            ck, fk = f"{OS_PREFIX}/trades_{yr}.csv", f"{OS_PREFIX}/funnel_{yr}.json"
            if not self.object_store.contains_key(ck):
                self.log(f"WARN missing {ck}")
                continue
            part = pd.read_csv(io.StringIO(self.object_store.read(ck)))
            dfs.append(part)
            funnels[str(yr)] = json.loads(self.object_store.read(fk)) if self.object_store.contains_key(fk) else {"rows": int(len(part))}
        if not dfs:
            self.log("FATAL no butterfly CSVs in ObjectStore")
            return

        df = pd.concat(dfs, ignore_index=True)
        for col in ("debit", "exit_val", "wing_w", "wing_pct", "combo_hs_rt", "gross_pnl", "gross_ret",
                    "combo_spd_pct", "spot_e", "iv_e", "iv_rv_ratio", "term_ratio", "vega_pnl", "theta_pnl", "gamma_pnl"):
            df[col] = pd.to_numeric(df[col], errors="coerce")
        df = df[df["debit"] > 0].copy()
        df["is_top100"] = df["universe_tier"] == "top100_px15"
        df["is_spd20"] = df["combo_spd_pct"] <= 0.20
        d50 = df[df["debit"] >= 50.0].copy()
        n_lt50 = int((df["debit"] < 50.0).sum())
        self.log(f"BFLY_ANL rows={len(df)} lt50={n_lt50} d50={len(d50)} yrs={sorted(df['year'].unique().tolist())}")

        # 1. Pure-mid 4-year overview
        ov_specs = []
        for v in VEHICLES:
            ov_specs.append((f"{v}_t100", d50[(d50["vehicle"] == v) & d50["is_top100"]]))
            ov_specs.append((f"{v}_all", d50[d50["vehicle"] == v]))
        for v in ("long_ib_5pct_monthly", "long_ib_10pct_monthly", "long_cfly_5pct_monthly", "long_cfly_5pct_front"):
            sub_v = d50[d50["vehicle"] == v]
            ov_specs.append((f"{v}_le500", sub_v[sub_v["debit"] <= 500]))
            ov_specs.append((f"{v}_gt500", sub_v[sub_v["debit"] > 500]))

        overview = {}
        for lbl, sb in ov_specs:
            p = self._mid_stats(sb, greeks=True)
            by_y = {str(y): self._compact_mid(sb[sb["year"] == y]) for y in YEARS}
            overview[lbl] = {"pooled": p, "by_year": _pack_map(by_y)}
            if lbl.endswith("_t100") or lbl.endswith("_le500"):
                self.log(f"MID4Y {lbl:28s} n={p['n']:4d} deb=${p.get('deb_p50')} mid={p.get('mid')}% p50={p.get('p50')}% "
                         f"win={p.get('win')}% t={p.get('t_cl')} "
                         + " ".join(f"{y%100}:{by_y[str(y)].get('mid')}" for y in YEARS))

        # 2. Affordability CDF
        afford = {}
        for uni, um in (("top100_px15", df["is_top100"]), ("all_liquid", pd.Series(True, index=df.index))):
            afford[uni] = {}
            for qn, qm in (("all_quotes", pd.Series(True, index=df.index)), ("spd20", df["is_spd20"])):
                afford[uni][qn] = {}
                for v in VEHICLES:
                    sub = df[(df["vehicle"] == v) & um & qm]
                    if sub.empty:
                        continue
                    deb = sub["debit"].to_numpy(float)
                    afford[uni][qn][v] = {
                        "n": int(len(sub)),
                        "pct_le": {str(th): _r((deb <= th).mean() * 100, 1) for th in AFFORD_THRESHOLDS},
                        "q": {"p25": _r(np.quantile(deb, 0.25), 0), "p50": _r(np.median(deb), 0),
                              "p75": _r(np.quantile(deb, 0.75), 0), "p90": _r(np.quantile(deb, 0.90), 0)},
                    }

        # 3. Debit-size bin distributions (pure mid)
        debit_bins = {}
        for v in VEHICLES:
            bv = df[df["vehicle"] == v]
            pooled_b = {lbl: self._mid_stats(bv[(bv["debit"] >= lo) & (bv["debit"] < hi)], greeks=(v in ("long_ib_5pct_monthly", "long_cfly_5pct_monthly")))
                        for (lo, hi), lbl in zip(DEBIT_BINS, DEBIT_LABELS)}
            ent = {"pooled": _pack_map(pooled_b)}
            if v in ("long_ib_5pct_monthly", "long_ib_10pct_monthly", "long_cfly_5pct_monthly", "long_cfly_5pct_front"):
                ent["by_year"] = {
                    str(yr): _pack_map({lbl: self._compact_mid(bv[(bv["year"] == yr) & (bv["debit"] >= lo) & (bv["debit"] < hi)])
                                        for (lo, hi), lbl in zip(DEBIT_BINS, DEBIT_LABELS)})
                    for yr in YEARS
                }
            debit_bins[v] = ent

        # 4. Conditional feature curves (pure mid)
        feat_specs = {
            "combo_spd_pct": ([(0, 0.05), (0.05, 0.10), (0.10, 0.20), (0.20, 0.35), (0.35, 10.0)], ["0-5%", "5-10%", "10-20%", "20-35%", "35%+"]),
            "spot_e": ([(5, 25), (25, 60), (60, 150), (150, 300), (300, 1e6)], ["$5-25", "$25-60", "$60-150", "$150-300", "$300+"]),
            "iv_e": ([(0, 0.30), (0.30, 0.45), (0.45, 0.65), (0.65, 10.0)], ["<30%", "30-45%", "45-65%", "65%+"]),
            "iv_rv_ratio": ([(0, 1.0), (1.0, 1.25), (1.25, 1.6), (1.6, 20.0)], ["<1.0", "1.0-1.25", "1.25-1.6", "1.6+"]),
            "wing_pct": ([(0, 0.04), (0.04, 0.065), (0.065, 0.09), (0.09, 0.13), (0.13, 1.0)], ["<4%", "4-6.5%", "6.5-9%", "9-13%", "13%+"]),
        }
        cond = {}
        for v in ("long_ib_5pct_monthly", "long_ib_10pct_monthly", "long_cfly_5pct_monthly"):
            bv = d50[d50["vehicle"] == v]
            cond[v] = {}
            for col, (bins, labels) in feat_specs.items():
                cond[v][col] = {
                    "pooled": _pack_map({lbl: self._compact_mid(bv[(bv[col] >= lo) & (bv[col] < hi)]) for (lo, hi), lbl in zip(bins, labels)}),
                    "by_year": {
                        str(yr): {lbl: _r(bv[(bv["year"] == yr) & (bv[col] >= lo) & (bv[col] < hi)]["gross_ret"].mean() * 100, 2)
                                  if not bv[(bv["year"] == yr) & (bv[col] >= lo) & (bv[col] < hi)].empty else None
                                  for (lo, hi), lbl in zip(bins, labels)}
                        for yr in YEARS
                    },
                }

        # 5. $1,000 Cash-Account T+1 Survival (PURE MID PRIMARY)
        def _sel(veh, t100=False, max_deb=None):
            m = d50["vehicle"] == veh
            if t100:
                m = m & d50["is_top100"]
            if max_deb is not None:
                m = m & (d50["debit"] <= max_deb)
            return d50[m]

        p_specs = [
            ("IB5m_t100_c1", "long_ib_5pct_monthly", True, None, 1, 1.00),
            ("IB5m_t100_c2", "long_ib_5pct_monthly", True, None, 2, 0.50),
            ("IB5m_all_c2", "long_ib_5pct_monthly", False, None, 2, 0.50),
            ("IB5m_all_c3", "long_ib_5pct_monthly", False, None, 3, 0.35),
            ("IB10m_t100_c1", "long_ib_10pct_monthly", True, None, 1, 1.00),
            ("IB10m_all_c2", "long_ib_10pct_monthly", False, None, 2, 0.50),
            ("IB5f_all_c2", "long_ib_5pct_front", False, None, 2, 0.50),
            ("CF5m_t100_c2", "long_cfly_5pct_monthly", True, None, 2, 0.50),
            ("CF5m_all_c2", "long_cfly_5pct_monthly", False, None, 2, 0.50),
            ("CF5m_all_c3", "long_cfly_5pct_monthly", False, None, 3, 0.35),
            ("CF10m_all_c2", "long_cfly_10pct_monthly", False, None, 2, 0.50),
            ("CF5f_all_c2", "long_cfly_5pct_front", False, None, 2, 0.50),
            ("IB5m_le500_c2", "long_ib_5pct_monthly", False, 500.0, 2, 0.50),
            ("CF5m_le500_c2", "long_cfly_5pct_monthly", False, 500.0, 2, 0.50),
        ]
        want_m = {"IB5m_t100_c2", "IB5m_all_c2", "IB10m_t100_c1", "IB5f_all_c2", "CF5m_t100_c2", "CF5m_all_c2", "CF10m_all_c2", "CF5f_all_c2"}
        port_1k, monthly_curves = [], {}
        for lbl, veh, t100, mdeb, conc, frac in p_specs:
            res = self._run_port(lbl, _sel(veh, t100, mdeb), 1000.0, conc, frac, t1_map, mc_seeds=200, do_boot=True, track_m=(lbl in want_m))
            if lbl in want_m and "monthly" in res:
                monthly_curves[lbl] = res.pop("monthly")
            port_1k.append(res)
            if lbl in ("IB5m_t100_c2", "IB10m_t100_c1", "CF5m_t100_c2", "CF5m_all_c2", "IB5m_all_c2"):
                bt = res.get("boot", {})
                self.log(f"P1K_MID {lbl:15s} end=${res['t_final']:.0f} dd={res['t_dd']}% n={res['t_taken']} "
                         f"bt_dd50={bt.get('p_dd50')}% l500={bt.get('p_l500')}% ref_c=${res['ref_comm']} ref_end=${res['ref_end_c']}")

        # 6. Capital Scaling Sweep (PURE MID PRIMARY)
        cap_defs = [
            ("IB5m_t100", _sel("long_ib_5pct_monthly", True)),
            ("IB10m_t100", _sel("long_ib_10pct_monthly", True)),
            ("CF5m_t100", _sel("long_cfly_5pct_monthly", True)),
        ]
        cap_sweep, cap_sweep_10pct = {}, {}
        for lbl, sub_c in cap_defs:
            debs = sub_c["debit"].to_numpy(float) if not sub_c.empty else np.array([])
            cap_sweep[lbl] = []
            for cap in (500, 1000, 2000, 5000, 10000, 25000, 50000):
                conc = min(5, max(1, int(cap // 1000)))
                frac = 1.0 if conc == 1 else min(0.50, max(0.20, 1.0 / conc))
                r = self._run_port(f"{lbl}_{cap}", sub_c, float(cap), conc, frac, t1_map, mc_seeds=50, do_boot=True)
                r["aff"] = _r((debs <= frac * cap).mean() * 100, 1) if len(debs) else 0.0
                r["p22_23"] = _r(r["t_yr"]["2022"] + r["t_yr"]["2023"], 1)
                r["p24_25"] = _r(r["t_yr"]["2024"] + r["t_yr"]["2025"], 1)
                cap_sweep[lbl].append(r)
            cap_sweep_10pct[lbl] = []
            for cap in (2000, 5000, 10000, 25000, 50000):
                r = self._run_port(f"{lbl}_10p_{cap}", sub_c, float(cap), 5, 0.10, t1_map, mc_seeds=50, do_boot=True)
                r["aff"] = _r((debs <= 0.10 * cap).mean() * 100, 1) if len(debs) else 0.0
                r["p22_23"] = _r(r["t_yr"]["2022"] + r["t_yr"]["2023"], 1)
                r["p24_25"] = _r(r["t_yr"]["2024"] + r["t_yr"]["2025"], 1)
                cap_sweep_10pct[lbl].append(r)

        # 7. Separate Fee & Real OPRA Spread Reference Section
        fee_spread_ref = {}
        for qn, qm in (("all_quotes", pd.Series(True, index=df.index)), ("spd20", df["is_spd20"])):
            fee_spread_ref[qn] = {}
            for v in VEHICLES:
                bv = df[(df["vehicle"] == v) & qm]
                rmap = {}
                for (lo, hi), lbl in zip(DRAG_BINS, DRAG_LABELS):
                    sb = bv[(bv["debit"] >= lo) & (bv["debit"] < hi)]
                    if sb.empty:
                        rmap[lbl] = {"n": 0}
                        continue
                    deb, hsrt = sb["debit"].to_numpy(float), sb["combo_hs_rt"].to_numpy(float)
                    gp, gr = sb["gross_pnl"].to_numpy(float), sb["gross_ret"].to_numpy(float)
                    net_num = float(np.mean((gp - COMM_RT) / deb))
                    denom = float(np.mean(hsrt / deb))
                    rmap[lbl] = {
                        "n": int(len(sb)), "mid_p": _r(gr.mean() * 100, 2),
                        "comm_p": _r(np.mean(COMM_RT / deb) * 100, 2),
                        "mc_p": _r(np.mean((gp - COMM_RT) / deb) * 100, 2),
                        "s25_p": _r(np.mean(0.25 * hsrt / deb) * 100, 2),
                        "n25_p": _r(np.mean((gp - 0.25 * hsrt - COMM_RT) / deb) * 100, 2),
                        "n50_p": _r(np.mean((gp - 0.50 * hsrt - COMM_RT) / deb) * 100, 2),
                        "n100_p": _r(np.mean((gp - 1.00 * hsrt - COMM_RT) / deb) * 100, 2),
                        "be_k": _r(net_num / denom if denom > 0 else float("nan"), 2),
                    }
                fee_spread_ref[qn][v] = _pack_map(rmap)

        payload = {
            "meta": {"years": list(YEARS), "total_rows": int(len(df)), "lt50_debit": n_lt50, "ref_comm_rt": COMM_RT},
            "funnels": funnels, "overview_4yr": overview, "afford": afford,
            "debit_bins": debit_bins, "cond": cond,
            "port_1k": _pack_list([_flat(r) for r in port_1k]), "monthly_curves": monthly_curves,
            "cap_sweep": {k: _pack_list([_flat(r) for r in v]) for k, v in cap_sweep.items()},
            "cap_sweep_10pct": {k: _pack_list([_flat(r) for r in v]) for k, v in cap_sweep_10pct.items()},
            "fee_spread_ref": fee_spread_ref,
        }
        raw_json = json.dumps(payload, separators=(",", ":"))
        chunk_sz = 950
        n_chunks = (len(raw_json) + chunk_sz - 1) // chunk_sz
        self.log(f"SUMMARY_JSON_BEGIN len={len(raw_json)} chunks={n_chunks}")
        for i in range(n_chunks):
            self.log(f"SUMMARY_JSON_CHUNK:{i}:{raw_json[i * chunk_sz:(i + 1) * chunk_sz]}")
        self.log("SUMMARY_JSON_END")
