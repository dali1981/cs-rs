"""Stage 1 Pre-Earnings IV Ramp Research (QCAlgorithm runner for QuantConnect Cloud).

Collects $10B+ EODHDUpcomingEarnings events across FY2025, then evaluates real OPRA QuoteBar
bid/ask spreads, combo fill-fraction economics, and native OptionUniverse IV (ΔIV vs Δ(σ√T))
with zero look-ahead and minimal log output.
"""

import bisect
from datetime import date, datetime, timedelta

import numpy as np
import pandas as pd
from AlgorithmImports import *  # noqa: F403

ENTRY_DAYS_BEFORE = 7
EXIT_DAYS_BEFORE = 2
ENTRY_TIME = (10, 0)
EXIT_TIME = (15, 45)
MIN_SHORT_DTE, MAX_SHORT_DTE = 3, 45
MIN_LONG_DTE, MAX_LONG_DTE = 14, 90
MIN_EXIT_DTE = 1
WING_PCT = 0.05
MIN_MARKET_CAP = 10e9
MIN_DEBIT = 50.0
COMM_PER_LEG_SIDE = 0.65
FILL_KS = (0.0, 0.25, 0.50, 1.0)
MAX_EVENTS = 240  # evenly sampled across Q1-Q4 2025 to stay fast and under RAM limits
VEHICLES = ("straddle-long", "strangle-long", "calendar-call", "calendar-put", "calendar-straddle")


class PreEarningsStage1CloudResearch(QCAlgorithm):
    def initialize(self):
        self.set_start_date(2025, 1, 1)
        self.set_end_date(2025, 12, 31)
        self.set_cash(100000)

        self.spy = self.add_equity("SPY", Resolution.DAILY).symbol
        self.large_caps: set[str] = set()
        self.eodhd_events: set[tuple[str, date]] = set()

        self.add_universe(self._on_fundamental)
        self.add_universe(EODHDUpcomingEarnings, self._on_eodhd)

    def _on_fundamental(self, fundamental):
        for f in fundamental:
            try:
                if f.market_cap >= MIN_MARKET_CAP:
                    self.large_caps.add(f.symbol.value.upper())
            except Exception:
                continue
        return []

    def _on_eodhd(self, items):
        for it in items:
            tk = it.symbol.value.upper()
            rd = it.report_date.date()
            if date(2025, 1, 1) <= rd <= date(2025, 12, 31):
                self.eodhd_events.add((tk, rd))
        return []

    def _shift_day(self, trading_days: list[date], anchor: date, offset: int):
        idx = bisect.bisect_left(trading_days, anchor)
        target = idx + offset
        return trading_days[target] if 0 <= target < len(trading_days) else None

    def _latest_close(self, sym, dt: datetime, mode):
        df = self.history(TradeBar, sym, dt - timedelta(minutes=15), dt, Resolution.MINUTE, data_normalization_mode=mode)
        if df is None or df.empty or "close" not in df.columns:
            return None
        s = df["close"].dropna()
        return float(s.iloc[-1]) if not s.empty else None

    def _fetch_quotes(self, leg_syms: list, dt: datetime) -> dict:
        # Verified live idx_names: ['expiry', 'strike', 'type', 'symbol', 'time']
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

    def _fetch_iv_map(self, canon_sym, d0: date, d1: date) -> dict:
        iv_map = {}
        hist = self.history[OptionUniverse](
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
                if c_day is not None and np.isfinite(iv) and iv > 0.0:
                    iv_map[(c.symbol.value, c_day)] = iv
        return iv_map

    def _clustered_t(self, rets, e_dates, x_dates) -> float:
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
        if s_val <= 0.0:
            return float("nan")
        return float(r.mean() / np.sqrt((len(r) / (len(r) - 1.0)) * s_val / (len(r) ** 2)))

    def on_end_of_algorithm(self):
        spy_hist = self.history(self.spy, datetime(2024, 12, 1), datetime(2025, 12, 31), Resolution.DAILY)
        trading_days = sorted({pd.Timestamp(ts).date() for ts in spy_hist.index.get_level_values(-1)})

        all_lc_events = sorted(
            [(tk, rd) for tk, rd in self.eodhd_events if tk in self.large_caps],
            key=lambda x: (x[1], x[0]),
        )
        # Keep only events whose exit date falls strictly inside trading_days (<= 2025-12-31)
        valid_window_events = []
        for tk, rd in all_lc_events:
            en = self._shift_day(trading_days, rd, -ENTRY_DAYS_BEFORE)
            ex = self._shift_day(trading_days, rd, -EXIT_DAYS_BEFORE)
            if en is not None and ex is not None and en < ex and en >= date(2025, 1, 2) and ex <= date(2025, 12, 31):
                valid_window_events.append((tk, rd, en, ex))

        if len(valid_window_events) > MAX_EVENTS:
            idxs = np.linspace(0, len(valid_window_events) - 1, MAX_EVENTS, dtype=int)
            events = [valid_window_events[i] for i in idxs]
        else:
            events = valid_window_events

        self.log(
            f"STAGE1 SOURCE=EODHDUpcomingEarnings | raw_eodhd={len(self.eodhd_events)} "
            f"| largecap_set={len(self.large_caps)} | lc_events={len(all_lc_events)} "
            f"| in_window={len(valid_window_events)} | sampled={len(events)}"
        )

        eq_cache = {}
        canon_cache = {}
        rows = []
        skip_counts = {"no_spot": 0, "no_chain": 0, "no_front": 0, "err": 0}

        for tk, ed, entry_d, exit_d in events:
            entry_dt = datetime(entry_d.year, entry_d.month, entry_d.day, *ENTRY_TIME)
            exit_dt = datetime(exit_d.year, exit_d.month, exit_d.day, *EXIT_TIME)
            added_opts = []
            try:
                if tk not in eq_cache:
                    eq = self.add_equity(tk, Resolution.MINUTE, data_normalization_mode=DataNormalizationMode.RAW)
                    eq.set_data_normalization_mode(DataNormalizationMode.RAW)
                    eq_cache[tk] = eq.symbol
                    canon_cache[tk] = self.add_option(tk, Resolution.MINUTE).symbol
                eq_sym = eq_cache[tk]

                raw_e = self._latest_close(eq_sym, entry_dt, DataNormalizationMode.RAW)
                adj_e = self._latest_close(eq_sym, entry_dt, DataNormalizationMode.ADJUSTED)
                raw_x = self._latest_close(eq_sym, exit_dt, DataNormalizationMode.RAW)
                adj_x = self._latest_close(eq_sym, exit_dt, DataNormalizationMode.ADJUSTED)
                if None in (raw_e, adj_e, raw_x, adj_x) or min(raw_e, adj_e, raw_x, adj_x) <= 0.0:
                    skip_counts["no_spot"] += 1
                    continue
                corp_action = abs((raw_x / raw_e - 1.0) - (adj_x / adj_e - 1.0)) > 0.02

                chain = list(self.option_chain_provider.get_option_contract_list(eq_sym, entry_dt))
                if not chain:
                    skip_counts["no_chain"] += 1
                    continue

                by_exp = {}
                for s in chain:
                    exp = s.id.date.date()
                    right = "C" if s.id.option_right == OptionRight.CALL else "P"
                    by_exp.setdefault(exp, {"C": {}, "P": {}})[right][float(s.id.strike_price)] = s
                exps = sorted(by_exp)
                front_exp = next(
                    (
                        e for e in exps
                        if e > ed
                        and MIN_SHORT_DTE <= (e - entry_d).days <= MAX_SHORT_DTE
                        and (e - exit_d).days >= MIN_EXIT_DTE
                    ),
                    None,
                )
                if front_exp is None:
                    skip_counts["no_front"] += 1
                    continue
                back_exp = next(
                    (e for e in exps if e > front_exp and MIN_LONG_DTE <= (e - entry_d).days <= MAX_LONG_DTE),
                    None,
                )

                fc, fp = by_exp[front_exp]["C"], by_exp[front_exp]["P"]
                vehicles = {}
                fb = sorted(set(fc) & set(fp))
                if fb:
                    k_atm = min(fb, key=lambda k: abs(k - raw_e))
                    vehicles["straddle-long"] = [(fc[k_atm], 1), (fp[k_atm], 1)]
                if fp and fc:
                    kp = min(fp, key=lambda k: abs(k - raw_e * (1.0 - WING_PCT)))
                    kc = min(fc, key=lambda k: abs(k - raw_e * (1.0 + WING_PCT)))
                    if kp < kc:
                        vehicles["strangle-long"] = [(fp[kp], 1), (fc[kc], 1)]
                if back_exp is not None:
                    bc, bp = by_exp[back_exp]["C"], by_exp[back_exp]["P"]
                    sc = sorted(set(fc) & set(bc))
                    if sc:
                        k_c = min(sc, key=lambda k: abs(k - raw_e))
                        vehicles["calendar-call"] = [(fc[k_c], -1), (bc[k_c], 1)]
                    sp = sorted(set(fp) & set(bp))
                    if sp:
                        k_p = min(sp, key=lambda k: abs(k - raw_e))
                        vehicles["calendar-put"] = [(fp[k_p], -1), (bp[k_p], 1)]
                    sb = sorted(set(fc) & set(bc) & set(fp) & set(bp))
                    if sb:
                        k_b = min(sb, key=lambda k: abs(k - raw_e))
                        vehicles["calendar-straddle"] = [(fc[k_b], -1), (fp[k_b], -1), (bc[k_b], 1), (bp[k_b], 1)]
                if not vehicles:
                    skip_counts["no_front"] += 1
                    continue

                uniq_syms = list({s.value: s for legs in vehicles.values() for s, _ in legs}.values())
                for s in uniq_syms:
                    self.add_option_contract(s, Resolution.MINUTE)
                    added_opts.append(s)

                q_e = self._fetch_quotes(uniq_syms, entry_dt)
                q_x = self._fetch_quotes(uniq_syms, exit_dt)
                iv_map = self._fetch_iv_map(canon_cache[tk], entry_d, exit_d)
                t_e = (front_exp - entry_d).days / 365.0
                t_x = (front_exp - exit_d).days / 365.0

                for vid, legs in vehicles.items():
                    valid = all(s.value in q_e and q_e[s.value][3] and s.value in q_x and q_x[s.value][3] for s, _ in legs)
                    rec = {
                        "symbol": tk, "earnings_date": str(ed),
                        "quarter": f"{ed.year}Q{(ed.month - 1) // 3 + 1}",
                        "entry_date": str(entry_d), "exit_date": str(exit_d),
                        "vehicle": vid, "n_legs": len(legs),
                        "corp_action": corp_action, "valid_quote": valid,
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
                        tag = f"k{int(k * 100):03d}"
                        rec[f"pnl_{tag}"] = pnl_k
                        rec[f"ret_{tag}"] = pnl_k / entry_mid if entry_mid > 0 else np.nan
                    rows.append(rec)
            except Exception as exc:
                skip_counts["err"] += 1
                if skip_counts["err"] <= 3:
                    self.log(f"EVENT_ERR {tk} {ed}: {type(exc).__name__}: {exc}")
            finally:
                for s in added_opts:
                    self.remove_security(s)

        self.log(f"STAGE1 SKIPS: {skip_counts}")
        if not rows:
            self.log("STAGE1 EMPTY: no trade rows collected.")
            return

        raw_df = pd.DataFrame(rows)
        valid_mask = raw_df["valid_quote"].fillna(False)
        corp_mask = ~raw_df["corp_action"].fillna(True)
        cap_mask = raw_df["debit"].fillna(-1.0) >= MIN_DEBIT
        clean_df = raw_df[valid_mask & corp_mask & cap_mask].copy()
        self.log(
            f"STAGE1 FUNNEL: raw={len(raw_df)} -> valid_nbbo={int(valid_mask.sum())} "
            f"-> no_corp_action={int((valid_mask & corp_mask).sum())} -> clean_debit>=50={len(clean_df)}"
        )
        if clean_df.empty:
            return

        ev_mech = (
            clean_df[clean_df["vehicle"] == "straddle-long"]
            .dropna(subset=["delta_iv", "delta_imp_move"])
            .drop_duplicates(["symbol", "earnings_date"])
        )
        self.log(f"STAGE1 MECHANISM_N={len(ev_mech)}")
        if not ev_mech.empty:
            for col, lbl in [("delta_iv", "Raw_dIV_vp"), ("delta_imp_move", "Rem_dSigSqrtT_pct")]:
                v = ev_mech[col].to_numpy(dtype=float) * 100.0
                self.log(
                    f"MECH {lbl}: n={len(v)} pct_pos={np.mean(v > 0)*100:.1f}% "
                    f"mean={v.mean():+.2f} med={np.median(v):+.2f} p25={np.quantile(v, 0.25):+.2f} p75={np.quantile(v, 0.75):+.2f}"
                )

        self.log("STAGE1 SPREAD_ANATOMY:")
        for vid in VEHICLES:
            sub = clean_df[clean_df["vehicle"] == vid]
            if sub.empty:
                continue
            self.log(
                f"SPD {vid:18s} n={len(sub):3d} leg_hs_p50={sub['leg_hs_cents'].median():5.2f}c "
                f"leg_hs_p90={sub['leg_hs_cents'].quantile(0.9):5.2f}c "
                f"leg_hs_p50_pct={sub['leg_hs_pct'].median()*100:5.2f}% "
                f"combo_spd_p50_pctdeb={sub['combo_spd_pct'].median()*100:5.1f}%"
            )

        self.log("STAGE1 FILL_LADDER (+$0.65/leg-side):")
        for vid in VEHICLES:
            sub = clean_df[clean_df["vehicle"] == vid]
            if sub.empty:
                continue
            gr = sub["gross_ret"].to_numpy(float)
            gu = sub["gross_pnl"].to_numpy(float)
            cap = sub["debit"].to_numpy(float)
            t_cl = self._clustered_t(gr, sub["entry_date"], sub["exit_date"])
            net_num = float(np.mean((gu - sub["comm_rt"].to_numpy(float)) / cap))
            be_k = net_num / float(np.mean(sub["combo_hs_rt"].to_numpy(float) / cap))
            be_c = net_num / float(np.mean(200.0 * sub["n_legs"].to_numpy(float) / cap)) * 100.0
            parts = [
                f"LAD {vid:18s} n={len(sub):3d} win={np.mean(gr>0)*100:4.1f}% "
                f"gr={gr.mean()*100:+6.2f}% gr$={gu.mean():+6.2f} med={np.median(gr)*100:+6.2f}% "
                f"t={t_cl:+5.2f} be_k={be_k:+.3f} be_hs_c={be_c:+.2f}"
            ]
            for k in FILL_KS:
                tag = f"k{int(k * 100):03d}"
                parts.append(f"k{k:.2f}={sub[f'ret_{tag}'].mean()*100:+6.2f}%/${sub[f'pnl_{tag}'].mean():+6.1f}")
            self.log(" | ".join(parts))

        self.log("STAGE1 GATES & QUARTERLY (k=0.25):")
        for vid in VEHICLES:
            sub = clean_df[clean_df["vehicle"] == vid]
            if sub.empty:
                continue
            gr = sub["gross_ret"].to_numpy(float)
            gu = sub["gross_pnl"].to_numpy(float)
            t_cl = self._clustered_t(gr, sub["entry_date"], sub["exit_date"])
            g1 = gr.mean() > 0 and gu.mean() > 0 and np.isfinite(t_cl) and t_cl >= 2.0
            g2 = len(sub) >= 150 and sub["ret_k025"].mean() > 0 and sub["pnl_k025"].mean() > 0
            qm = sub.groupby("quarter")["ret_k025"].mean()
            q_str = " ".join(f"{q}:{v*100:+.1f}%" for q, v in sorted(qm.items()))
            ex3 = sub.sort_values("ret_k025", ascending=False).iloc[3:]["ret_k025"].mean() if len(sub) > 3 else float("nan")
            g3 = int((qm > 0).sum()) >= 3 and np.isfinite(ex3) and ex3 > 0
            verdict = "PASS->Stage2" if (g1 and g2 and g3) else "NO-GO"
            self.log(
                f"GATE {vid:18s} G1={'P' if g1 else 'F'} G2={'P' if g2 else 'F'} "
                f"G3={'P' if g3 else 'F'} pos_q={int((qm>0).sum())}/{len(qm)} "
                f"ex3={ex3*100:+.2f}% verdict={verdict} | {q_str}"
            )
