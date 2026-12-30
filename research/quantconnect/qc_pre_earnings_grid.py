"""Parameterized Pre-Earnings Long-Vol Grid & Blind OOS Validator (QuantConnect Cloud).

Uses real OPRA minute QuoteBars and EODHDUpcomingEarnings with NO $10B+ market-cap filter:
- Universe: top 100 highest-dollar-volume US optionable equities (price >= $15)
- Exit: exact BMO/AMC T_last (15:45 ET strictly before earnings release)
- Grid: W15/W10/W5/W3 x front/monthly ATM long straddles
- Live entry-quote filter: max leg spread <= 6%, combo spread <= 10%
- Frozen FY2025 rules evaluated blind (zero re-fitting) when STUDY_YEAR = 2024
"""

import bisect
import math
from datetime import date, datetime, timedelta

import numpy as np
import pandas as pd
from scipy.optimize import brentq
from scipy.stats import norm
from AlgorithmImports import *  # noqa: F403

STUDY_YEAR = 2024  # Change to 2025 to reproduce discovery run; keep 2024 for blind OOS
WINDOWS = (("W15", 15), ("W10", 10), ("W5", 5), ("W3", 3))
EXPIRIES = ("front", "monthly")
ENTRY_TIME = (15, 45)
EXIT_TIME = (15, 45)
MAX_TICKERS = 100
MAX_EVENTS = 360
MIN_PRICE = 15.0
MIN_FRONT_MAX_DTE = 35
MIN_MONTHLY_DTE, MAX_MONTHLY_DTE = 25, 65
MIN_EXIT_DTE = 1
MIN_DEBIT = 50.0
MAX_LEG_SPD_PCT = 0.06
MAX_COMBO_SPD_PCT = 0.10
COMM_RT = 4 * 0.65  # 2-leg straddle, 2 sides
FILL_KS = (0.0, 0.25, 0.50, 1.0)
RATE = 0.05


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


class PreEarningsGridOos(QCAlgorithm):
    def initialize(self):
        self.set_start_date(STUDY_YEAR, 1, 1)
        self.set_end_date(STUDY_YEAR, 12, 31)
        self.set_cash(100000)

        self.spy = self.add_equity("SPY", Resolution.DAILY).symbol
        self.dv_sum: dict[str, float] = {}
        self.dv_cnt: dict[str, int] = {}
        self.eodhd_map: dict[tuple[str, date], str] = {}

        self.add_universe(self._on_coarse)
        self.add_universe(EODHDUpcomingEarnings, self._on_eodhd)

    def _on_coarse(self, fundamental):
        for f in fundamental:
            try:
                if f.price >= MIN_PRICE and f.dollar_volume > 0:
                    tk = f.symbol.value.upper()
                    self.dv_sum[tk] = self.dv_sum.get(tk, 0.0) + float(f.dollar_volume)
                    self.dv_cnt[tk] = self.dv_cnt.get(tk, 0) + 1
            except Exception:
                continue
        return []

    def _on_eodhd(self, items):
        y_start, y_end = date(STUDY_YEAR, 1, 1), date(STUDY_YEAR, 12, 31)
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
            datetime(STUDY_YEAR - 1, 11, 15),
            datetime(STUDY_YEAR, 12, 31),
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

    def _clustered_t(self, rets, e_dates, x_dates):
        r = np.asarray(rets, dtype=float)
        ok = np.isfinite(r)
        if ok.sum() < 2:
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

    def _fmt_row(self, label, sub):
        if sub.empty:
            return f"  {label:28s} n=  0"
        gr = sub["gross_ret"].to_numpy(float)
        gu = sub["gross_pnl"].to_numpy(float)
        cap = sub["debit"].to_numpy(float)
        t_cl = self._clustered_t(gr, sub["entry_date"], sub["exit_date"])
        net_num = float(np.mean((gu - COMM_RT) / cap))
        be_k = net_num / float(np.mean(sub["combo_hs_rt"].to_numpy(float) / cap))
        div_pos = sub["delta_iv"].dropna()
        dim_pos = sub["delta_imp_move"].dropna()
        parts = [
            f"  {label:28s} n={len(sub):3d} spd={sub['combo_spd_pct'].median()*100:3.1f}% "
            f"win={np.mean(gr>0)*100:4.1f}% dIV+={np.mean(div_pos>0)*100 if len(div_pos) else np.nan:4.1f}% "
            f"dim+={np.mean(dim_pos>0)*100 if len(dim_pos) else np.nan:4.1f}% "
            f"gr={gr.mean()*100:+5.2f}%/${gu.mean():+6.1f} t={t_cl:+5.2f} be_k={be_k:+.2f}"
        ]
        for k in FILL_KS:
            tag = f"k{int(k*100):03d}"
            parts.append(f"k{k:.2f}={sub[f'ret_{tag}'].mean()*100:+5.2f}%/${sub[f'pnl_{tag}'].mean():+6.1f}")
        return " | ".join(parts)

    def _fmt_rule_detail(self, label, sub):
        if sub.empty:
            return
        qm = sub.groupby("quarter")["ret_k025"].mean()
        q_str = " ".join(f"{q}:{v*100:+.1f}%" for q, v in sorted(qm.items()))
        ex3 = sub.sort_values("ret_k025", ascending=False).iloc[3:]["ret_k025"].mean() if len(sub) > 3 else float("nan")
        g = sub.dropna(subset=["vega_pnl"])
        g_str = (
            f"V=${g['vega_pnl'].mean():+.0f} Th=${g['theta_pnl'].mean():+.0f} "
            f"G=${g['gamma_pnl'].mean():+.0f} D=${g['delta_pnl'].mean():+.0f} "
            f"U=${g['unexp_pnl'].mean():+.0f} mid=${g['gross_pnl'].mean():+.0f}"
            if not g.empty else "greeks=n/a"
        )
        self.log(f"    Q[{label}] pos_q={int((qm>0).sum())}/{len(qm)} ex3={ex3*100:+.2f}% | {q_str} | {g_str}")

    def on_end_of_algorithm(self):
        spy_hist = self.history(
            self.spy,
            datetime(STUDY_YEAR - 1, 11, 15),
            datetime(STUDY_YEAR, 12, 31),
            Resolution.DAILY,
        )
        days = sorted({pd.Timestamp(ts).date() for ts in spy_hist.index.get_level_values(-1)})
        day_set = set(days)

        ev_tickers = {tk for tk, _ in self.eodhd_map}
        ranked = sorted(
            [(self.dv_sum[tk] / self.dv_cnt[tk], tk) for tk in ev_tickers if self.dv_cnt.get(tk, 0) >= 20],
            reverse=True,
        )
        top_tickers = {tk for _, tk in ranked[:MAX_TICKERS]}
        top10_preview = [tk for _, tk in ranked[:10]]

        valid_events = []
        y_min_en, y_max_ex = date(STUDY_YEAR, 1, 2), date(STUDY_YEAR, 12, 31)
        for (tk, ed), rt in sorted(self.eodhd_map.items(), key=lambda x: (x[0][1], x[0][0])):
            if tk not in top_tickers:
                continue
            ex_d = self._exit_date_bmo_amc(days, day_set, ed, rt)
            en15 = self._shift(days, ex_d, -15) if ex_d else None
            if ex_d and en15 and en15 >= y_min_en and ex_d <= y_max_ex:
                valid_events.append((tk, ed, rt, ex_d))

        if len(valid_events) > MAX_EVENTS:
            idxs = np.linspace(0, len(valid_events) - 1, MAX_EVENTS, dtype=int)
            events = [valid_events[i] for i in idxs]
        else:
            events = valid_events

        self.log(
            f"GRID{STUDY_YEAR} TOP{MAX_TICKERS}_DVOL (NO mcap filter, px>=$15) | eodhd_all={len(self.eodhd_map)} "
            f"| valid_top100_ev={len(valid_events)} | sampled={len(events)} | top10={top10_preview}"
        )

        eq_sym_cache = {}
        eq_raw_cache = {}
        eq_adj_cache = {}
        rows = []
        skips = {"no_daily": 0, "no_chain": 0, "err": 0}

        for tk, ed, rt, ex_d in events:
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
                if ex_d not in raw_map or ex_d not in adj_map:
                    skips["no_daily"] += 1
                    continue

                ex_dt = datetime(ex_d.year, ex_d.month, ex_d.day, *EXIT_TIME)
                en15_d = self._shift(days, ex_d, -15)
                if en15_d is None:
                    skips["no_daily"] += 1
                    continue
                chain = list(self.option_chain_provider.get_option_contract_list(eq_sym, datetime(en15_d.year, en15_d.month, en15_d.day, *ENTRY_TIME)))
                if not chain:
                    skips["no_chain"] += 1
                    continue

                by_exp = {}
                for s in chain:
                    exp = s.id.date.date()
                    r_str = "C" if s.id.option_right == OptionRight.CALL else "P"
                    by_exp.setdefault(exp, {"C": {}, "P": {}})[r_str][float(s.id.strike_price)] = s
                exps = sorted(by_exp)

                plans = []
                date_to_syms: dict[date, dict[str, object]] = {ex_d: {}}
                for w_name, w_days in WINDOWS:
                    en_d = self._shift(days, ex_d, -w_days)
                    if en_d is None or en_d not in raw_map or en_d not in adj_map:
                        continue
                    spot_e, spot_x = raw_map[en_d], raw_map[ex_d]
                    if abs((spot_x / spot_e - 1.0) - (adj_map[ex_d] / adj_map[en_d] - 1.0)) > 0.02:
                        continue
                    f_exp = next((e for e in exps if e > ed and (e - ex_d).days >= MIN_EXIT_DTE and (e - en_d).days <= MIN_FRONT_MAX_DTE), None)
                    m_exp = next((e for e in exps if (f_exp is None or e > f_exp) and MIN_MONTHLY_DTE <= (e - en_d).days <= MAX_MONTHLY_DTE), None)
                    if f_exp is None and m_exp is None:
                        continue
                    rv20 = self._rv_20d(adj_map, days, en_d)
                    w_legs = {}
                    for exp_kind, exp in (("front", f_exp), ("monthly", m_exp)):
                        if exp is None:
                            continue
                        both = sorted(set(by_exp[exp]["C"]) & set(by_exp[exp]["P"]))
                        if not both:
                            continue
                        k_atm = min(both, key=lambda k: abs(k - spot_e))
                        c_s, p_s = by_exp[exp]["C"][k_atm], by_exp[exp]["P"][k_atm]
                        w_legs[exp_kind] = (exp, k_atm, c_s, p_s)
                        date_to_syms.setdefault(en_d, {})
                        for s in (c_s, p_s):
                            date_to_syms[en_d][s.value] = s
                            date_to_syms[ex_d][s.value] = s
                    if w_legs:
                        plans.append((w_name, en_d, spot_e, spot_x, rv20, w_legs))

                if not plans:
                    continue

                all_syms = list({sv: s for mp in date_to_syms.values() for sv, s in mp.items()}.values())
                for s in all_syms:
                    self.add_option_contract(s, Resolution.MINUTE)
                    added.append(s)

                q_by_date = {}
                for d_q, smap in date_to_syms.items():
                    if smap:
                        q_by_date[d_q] = self._fetch_quotes(
                            list(smap.values()),
                            datetime(d_q.year, d_q.month, d_q.day, *(EXIT_TIME if d_q == ex_d else ENTRY_TIME)),
                        )

                for w_name, en_d, spot_e, spot_x, rv20, w_legs in plans:
                    en_dt = datetime(en_d.year, en_d.month, en_d.day, *ENTRY_TIME)
                    dt_days = (ex_dt - en_dt).total_seconds() / 86400.0
                    qe_map, qx_map = q_by_date.get(en_d, {}), q_by_date.get(ex_d, {})

                    ivs_entry = {}
                    for ek, (exp, k_atm, c_s, p_s) in w_legs.items():
                        if c_s.value in qe_map and qe_map[c_s.value][3] and p_s.value in qe_map and qe_map[p_s.value][3]:
                            te = self._t_yr(en_dt, exp)
                            mc = 0.5 * (qe_map[c_s.value][1] + qe_map[c_s.value][2])
                            mp = 0.5 * (qe_map[p_s.value][1] + qe_map[p_s.value][2])
                            ic, ip = bs_iv(mc, spot_e, k_atm, te, RATE, "C"), bs_iv(mp, spot_e, k_atm, te, RATE, "P")
                            vals = [v for v in (ic, ip) if v is not None]
                            if vals:
                                ivs_entry[ek] = float(np.mean(vals))
                    term_ratio = (
                        ivs_entry["front"] / ivs_entry["monthly"]
                        if ("front" in ivs_entry and "monthly" in ivs_entry and ivs_entry["monthly"] > 0)
                        else float("nan")
                    )

                    for ek, (exp, k_atm, c_s, p_s) in w_legs.items():
                        if not (
                            c_s.value in qe_map and qe_map[c_s.value][3]
                            and p_s.value in qe_map and qe_map[p_s.value][3]
                            and c_s.value in qx_map and qx_map[c_s.value][3]
                            and p_s.value in qx_map and qx_map[p_s.value][3]
                        ):
                            continue
                        qc_e, qp_e = qe_map[c_s.value], qe_map[p_s.value]
                        qc_x, qp_x = qx_map[c_s.value], qx_map[p_s.value]
                        mc_e, mp_e = 0.5 * (qc_e[1] + qc_e[2]), 0.5 * (qp_e[1] + qp_e[2])
                        mc_x, mp_x = 0.5 * (qc_x[1] + qc_x[2]), 0.5 * (qp_x[1] + qp_x[2])
                        debit = 100.0 * (mc_e + mp_e)
                        if debit < MIN_DEBIT:
                            continue
                        max_leg_spd = max((qc_e[2] - qc_e[1]) / mc_e, (qp_e[2] - qp_e[1]) / mp_e)
                        combo_spd_pct = 100.0 * ((qc_e[2] - qc_e[1]) + (qp_e[2] - qp_e[1])) / debit
                        if max_leg_spd > MAX_LEG_SPD_PCT or combo_spd_pct > MAX_COMBO_SPD_PCT:
                            continue

                        gross_pnl = 100.0 * (mc_x + mp_x) - debit
                        combo_hs_rt = 50.0 * ((qc_e[2] - qc_e[1]) + (qp_e[2] - qp_e[1]) + (qc_x[2] - qc_x[1]) + (qp_x[2] - qp_x[1]))

                        te, tx = self._t_yr(en_dt, exp), self._t_yr(ex_dt, exp)
                        ic_e, ip_e = bs_iv(mc_e, spot_e, k_atm, te, RATE, "C"), bs_iv(mp_e, spot_e, k_atm, te, RATE, "P")
                        ic_x, ip_x = bs_iv(mc_x, spot_x, k_atm, tx, RATE, "C"), bs_iv(mp_x, spot_x, k_atm, tx, RATE, "P")
                        ev = [v for v in (ic_e, ip_e) if v is not None]
                        xv = [v for v in (ic_x, ip_x) if v is not None]
                        iv_e = float(np.mean(ev)) if ev else float("nan")
                        iv_x = float(np.mean(xv)) if xv else float("nan")
                        d_iv = (iv_x - iv_e) if (np.isfinite(iv_e) and np.isfinite(iv_x)) else float("nan")
                        d_im = (iv_x * math.sqrt(tx) - iv_e * math.sqrt(te)) if (np.isfinite(iv_e) and np.isfinite(iv_x) and te > 0 and tx > 0) else float("nan")

                        d_p = g_p = th_p = v_p = float("nan")
                        if None not in (ic_e, ip_e, ic_x, ip_x):
                            ds = spot_x - spot_e
                            d_p = g_p = th_p = v_p = 0.0
                            for right_s, iv0, iv1 in (("C", ic_e, ic_x), ("P", ip_e, ip_x)):
                                dl, gm, th, vg = bs_greeks(spot_e, k_atm, te, iv0, RATE, right_s)
                                d_p += 100.0 * dl * ds
                                g_p += 50.0 * gm * ds * ds
                                th_p += 100.0 * th * dt_days
                                v_p += 100.0 * vg * (iv1 - iv0) * 100.0

                        rec = {
                            "symbol": tk, "ed": str(ed), "quarter": f"{ed.year}Q{(ed.month - 1) // 3 + 1}",
                            "rt": rt, "window": w_name, "expiry": ek,
                            "entry_date": str(en_d), "exit_date": str(ex_d),
                            "spot_e": spot_e, "spot_x": spot_x, "strike": k_atm,
                            "debit": debit, "gross_pnl": gross_pnl, "gross_ret": gross_pnl / debit,
                            "combo_spd_pct": combo_spd_pct, "combo_hs_rt": combo_hs_rt,
                            "iv_e": iv_e, "iv_x": iv_x, "rv_20d": rv20,
                            "iv_rv_ratio": (iv_e / rv20) if (np.isfinite(iv_e) and np.isfinite(rv20) and rv20 > 0) else float("nan"),
                            "term_ratio": term_ratio,
                            "delta_iv": d_iv, "delta_imp_move": d_im,
                            "delta_pnl": d_p, "gamma_pnl": g_p, "theta_pnl": th_p, "vega_pnl": v_p,
                            "unexp_pnl": (gross_pnl - (d_p + g_p + th_p + v_p)) if np.isfinite(v_p) else float("nan"),
                        }
                        for k in FILL_KS:
                            pk = gross_pnl - k * combo_hs_rt - COMM_RT
                            tag = f"k{int(k*100):03d}"
                            rec[f"pnl_{tag}"] = pk
                            rec[f"ret_{tag}"] = pk / debit
                        rows.append(rec)
            except Exception as exc:
                skips["err"] += 1
                if skips["err"] <= 3:
                    self.log(f"ERR {tk} {ed}: {type(exc).__name__}: {exc}")
            finally:
                for s in added:
                    self.remove_security(s)

        self.log(f"GRID{STUDY_YEAR} SKIPS: {skips} | TOTAL_TIGHT10_ROWS={len(rows)}")
        if not rows:
            return
        df = pd.DataFrame(rows)

        self.log(f"=== GRID 1 ({STUDY_YEAR}): UNCONDITIONAL (WINDOW x EXPIRY, leg<=6% & combo<=10%) ===")
        for w_name, _ in WINDOWS:
            for ek in EXPIRIES:
                self.log(self._fmt_row(f"{w_name}_{ek}", df[(df["window"] == w_name) & (df["expiry"] == ek)]))

        w10m = df[(df["window"] == "W10") & (df["expiry"] == "monthly")]
        w10f = df[(df["window"] == "W10") & (df["expiry"] == "front")]

        self.log(f"=== FROZEN 2025 RULES: BLIND CHECK ON {STUDY_YEAR} (ZERO RE-FITTING) ===")
        frozen_rules = [
            ("R1_W10m_IV/RV<=1.10", w10m[w10m["iv_rv_ratio"] <= 1.10]),
            ("R2_W10f_IV/RV<=1.17", w10f[w10f["iv_rv_ratio"] <= 1.17]),
            ("R3_W10m_spd<=3%", w10m[w10m["combo_spd_pct"] <= 0.03]),
            ("R4_W10m_IVRV<=1.10&spd<=3%", w10m[(w10m["iv_rv_ratio"] <= 1.10) & (w10m["combo_spd_pct"] <= 0.03)]),
            ("R5_W10m_unconditional", w10m),
        ]
        for label, sub in frozen_rules:
            self.log(self._fmt_row(label, sub))
            self._fmt_rule_detail(label, sub)

        self.log(f"=== {STUDY_YEAR} IV/RV TERCILE MONOTONICITY CHECK ===")
        for lbl, base in (("W10_monthly", w10m), ("W10_front", w10f)):
            vals = base["iv_rv_ratio"].dropna()
            if len(vals) >= 18 and vals.nunique() >= 3:
                p33, p67 = float(np.quantile(vals, 1.0 / 3.0)), float(np.quantile(vals, 2.0 / 3.0))
                self.log(self._fmt_row(f"{lbl}_low<={p33:.2f}", base[base["iv_rv_ratio"] <= p33]))
                self.log(self._fmt_row(f"{lbl}_mid", base[(base["iv_rv_ratio"] > p33) & (base["iv_rv_ratio"] < p67)]))
                self.log(self._fmt_row(f"{lbl}_hi>={p67:.2f}", base[base["iv_rv_ratio"] >= p67]))

        r1 = w10m[w10m["iv_rv_ratio"] <= 1.10].sort_values("pnl_k025", ascending=False)
        if not r1.empty:
            self.log(f"=== R1 (W10_monthly IV/RV<=1.10) TOP 5 & WORST 5 TRADES ({STUDY_YEAR}) ===")
            for tag, part in (("TOP", r1.head(5)), ("WORST", r1.tail(5))):
                for _, r in part.iterrows():
                    self.log(
                        f"  {tag:5s} {r['symbol']:5s} ED={r['ed']} S={r['spot_e']:.1f}->{r['spot_x']:.1f} "
                        f"deb=${r['debit']:.0f} IV/RV={r['iv_rv_ratio']:.2f} "
                        f"IV={r['iv_e']*100:.0f}%->{r['iv_x']*100:.0f}% "
                        f"mid=${r['gross_pnl']:+.0f} k0.25=${r['pnl_k025']:+.0f} ({r['ret_k025']*100:+.1f}%)"
                    )
