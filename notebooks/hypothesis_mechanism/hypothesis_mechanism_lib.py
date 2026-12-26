"""Hypothesis-first mechanism & payoff diagnostics consuming Rust ``cs_rust`` PyO3 FFI.

Strictly delegates ALL return distributions, win/loss statistics, mechanism distributions,
conditional hypothesis evaluations, dual-date clustered inference, cross-trial SR variance,
and cost-stress / breakeven half-spread math to ``cs_rust`` (zero duplicated math in Python).

Key separation of concerns:
- **Unconditional payoff/inference/cost-stress** runs on ALL Stage-1 clean trades per vehicle
  (matching Rust ``cs evaluate`` 1:1 with strict ``assert`` parity via ``verify_cli_ffi_parity``).
- **Pure-print evaluation** runs identically on ALL clean ``all_print == True`` trades per vehicle.
- **Conditional mechanism→payoff evaluation** joins the deduplicated event-level reference
  mechanism series onto each vehicle by ``(symbol, earnings_date)`` so Table 1/Panel A and
  Table 3/Panel C share the exact same underlying market mechanism observations, and explicitly
  tracks ``mech_missing_n``.
"""

from __future__ import annotations

import json
import math
import os
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import cs_rust
import matplotlib.pyplot as plt
import matplotlib.ticker as mtick
import numpy as np
import pandas as pd

_SIGNAL_RISK_ALLOC_DIR = Path(__file__).resolve().parent.parent / "signal_risk_allocation"
if str(_SIGNAL_RISK_ALLOC_DIR) not in sys.path:
    sys.path.insert(0, str(_SIGNAL_RISK_ALLOC_DIR))

import portfolio_lib as plib

EASTERN_TZ = "America/New_York"
COST_HS_PCTS: list[float] = [0.0, 0.01, 0.02, 0.05]
DEFAULT_COMM_PER_LEG_SIDE: float = 0.65
MECHANISM_REF_PRIORITY: tuple[str, ...] = (
    "straddle-long",
    "straddle-short",
    "strangle-long",
    "strangle-short",
    "iron-butterfly-short",
    "butterfly-call-long",
    "vertical-call-long",
    "vertical-put-long",
    "calendar-straddle",
    "calendar-call",
    "calendar-put",
)
REQUIRED_HYPOTHESIS_MATRIX_COLS: frozenset[str] = frozenset(
    {
        "signal_name",
        "vehicle_id",
        "symbol",
        "earnings_date",
        "entry_time",
        "exit_time",
        "spot_entry",
        "spot_exit",
        "spot_ret_pct",
        "iv_entry",
        "iv_exit",
        "iv_change",
        "entry_net_cost",
        "expected_move_100x",
        "total_pnl",
        "trading_costs",
        "min_capital_floor",
        "n_legs",
        "gross_leg_premium_entry",
        "gross_leg_premium_exit",
        "all_print",
        "has_static_arb_violation",
        "is_0dte_exit",
    }
)

# Transparent verdict classification thresholds (displayed in explorer & audit).
VERDICT_MECH_MIN_FIRED_RATE: float = 0.50
VERDICT_TAIL_MIN_FIRED_RATE: float = 0.35
VERDICT_MIN_CAPTURABLE_BE_HS: float = 0.01  # +1.0% half-spread on leg mid
PARITY_ATOL: float = 1e-12


@dataclass(frozen=True)
class MechanismSpec:
    """Definition of a single observable market mechanism metric."""

    column: str
    label: str
    unit: str  # "vol_pts" | "ratio" | "pct"
    threshold: float
    expect_above: bool
    display_scale: float = 1.0
    extra_tail_thresholds: tuple[float, ...] = ()

    @property
    def unit_suffix(self) -> str:
        if self.unit == "vol_pts":
            return " vp"
        if self.unit == "ratio":
            return "×"
        return "%"

    def fmt_val(self, val: float | None, signed: bool = True) -> str:
        if val is None or not math.isfinite(val):
            return "n/a"
        scaled = val * self.display_scale
        if self.unit == "ratio":
            return f"{scaled:.2f}×"
        if signed:
            return f"{scaled:+.2f}{self.unit_suffix}"
        return f"{scaled:.2f}{self.unit_suffix}"


@dataclass(frozen=True)
class InstrumentSpec:
    """Instrument expressing a hypothesis."""

    vehicle_id: str
    role_note: str
    expect_above_override: bool | None = None


@dataclass(frozen=True)
class HypothesisSpec:
    """Plain-English hypothesis definition mapped to mechanism metric(s) and instruments."""

    hid: str
    title: str
    plain_english: str
    windows: tuple[str, ...]  # ("pre",), ("cross",), or ("pre", "cross")
    primary: MechanismSpec
    instruments: tuple[InstrumentSpec, ...]
    secondary: tuple[MechanismSpec, ...] = ()
    diagnostic_note: str = ""
    is_convexity_tail_hypothesis: bool = False
    # Optional secondary mechanism column(s) that jointly/alternatively confirm the
    # economic premise when the diffusive primary proxy has known scaling bias (e.g., H3).
    confirm_secondary_columns: tuple[str, ...] = ()


HYPOTHESIS_CATALOG: tuple[HypothesisSpec, ...] = (
    HypothesisSpec(
        hid="H1",
        title="Pre-earnings IV ramp",
        plain_english="Implied volatility increases in the 5 trading days before earnings (7->2d).",
        windows=("pre",),
        primary=MechanismSpec(
            column="iv_change",
            label="ΔIV (iv_exit - iv_entry)",
            unit="vol_pts",
            threshold=0.0,
            expect_above=True,
            display_scale=100.0,
        ),
        secondary=(
            MechanismSpec(
                column="iv_change_pct",
                label="Relative ΔIV / iv_entry",
                unit="pct",
                threshold=0.0,
                expect_above=True,
                display_scale=100.0,
            ),
        ),
        instruments=(
            InstrumentSpec("straddle-long", "Pure long vol / ATM vega"),
            InstrumentSpec("strangle-long", "Cheaper OTM long vol"),
            InstrumentSpec("calendar-call", "Long back vs short front call"),
            InstrumentSpec("calendar-put", "Long back vs short front put"),
            InstrumentSpec("calendar-straddle", "Double calendar ATM"),
        ),
        diagnostic_note="Does IV actually rise? When it rises, does vega profit beat theta decay and spread?",
    ),
    HypothesisSpec(
        hid="H2",
        title="Pre-earnings calm drift (theta > gamma)",
        plain_english="Before earnings (7->2d), stocks move less than implied so selling vol or pinning collects theta.",
        windows=("pre",),
        primary=MechanismSpec(
            column="realized_to_implied_move",
            label="|spot move| / diffusive implied",
            unit="ratio",
            threshold=1.0,
            expect_above=False,
            display_scale=1.0,
            extra_tail_thresholds=(1.5, 2.0),
        ),
        secondary=(
            MechanismSpec(
                column="iv_change",
                label="ΔIV (iv_exit - iv_entry)",
                unit="vol_pts",
                threshold=0.0,
                expect_above=False,
                display_scale=100.0,
            ),
        ),
        instruments=(
            InstrumentSpec("strangle-short", "Short OTM vol (undefined risk)"),
            InstrumentSpec("straddle-short", "Short ATM vol (undefined risk)"),
            InstrumentSpec("iron-butterfly-short", "Defined-risk ATM pinning"),
            InstrumentSpec("butterfly-call-long", "Defined-risk call butterfly pin"),
        ),
        diagnostic_note="Do stocks stay calmer than implied? How often do tail moves wipe out the small wins?",
    ),
    HypothesisSpec(
        hid="H3",
        title="Cross-earnings IV crush > realized jump",
        plain_english="Across earnings (-1->+1d), options overprice the announcement jump so IV crush exceeds the stock move.",
        windows=("cross",),
        primary=MechanismSpec(
            column="realized_to_implied_move",
            label="|spot move| / diffusive implied",
            unit="ratio",
            threshold=1.0,
            expect_above=False,
            display_scale=1.0,
            extra_tail_thresholds=(1.5, 2.0),
        ),
        secondary=(
            MechanismSpec(
                column="realized_to_straddle_implied",
                label="|spot move| / ATM straddle-implied",
                unit="ratio",
                threshold=1.0,
                expect_above=False,
                display_scale=1.0,
                extra_tail_thresholds=(1.5, 2.0),
            ),
            MechanismSpec(
                column="iv_change",
                label="IV crush ΔIV (iv_exit - iv_entry)",
                unit="vol_pts",
                threshold=0.0,
                expect_above=False,
                display_scale=100.0,
            ),
        ),
        confirm_secondary_columns=("realized_to_straddle_implied", "iv_change"),
        instruments=(
            InstrumentSpec("straddle-short", "Short ATM straddle"),
            InstrumentSpec("strangle-short", "Short OTM strangle"),
            InstrumentSpec("iron-butterfly-short", "Defined-risk iron butterfly"),
            InstrumentSpec("butterfly-call-long", "Defined-risk call butterfly pin"),
        ),
        diagnostic_note=(
            "Reports BOTH diffusive sqrt(H/252) implied ratio (understates 1-night earnings jumps when "
            "DTE_front > H) AND exact ATM straddle-implied move ratio (|entry_net_cost| / 100), plus ΔIV crush."
        ),
    ),
    HypothesisSpec(
        hid="H4",
        title="Cross-earnings fat-tail jump / cheap convexity",
        plain_english="Across earnings (-1->+1d), surprise moves exceed implied move enough to pay for long vol.",
        windows=("cross",),
        primary=MechanismSpec(
            column="realized_to_implied_move",
            label="|spot move| / diffusive implied",
            unit="ratio",
            threshold=1.0,
            expect_above=True,
            display_scale=1.0,
            extra_tail_thresholds=(1.5, 2.0),
        ),
        secondary=(
            MechanismSpec(
                column="realized_to_straddle_implied",
                label="|spot move| / ATM straddle-implied",
                unit="ratio",
                threshold=1.0,
                expect_above=True,
                display_scale=1.0,
                extra_tail_thresholds=(1.5, 2.0),
            ),
            MechanismSpec(
                column="abs_spot_ret_pct",
                label="|spot return| across announcement",
                unit="pct",
                threshold=5.0,
                expect_above=True,
                display_scale=1.0,
            ),
        ),
        instruments=(
            InstrumentSpec("straddle-long", "Long ATM straddle convexity"),
            InstrumentSpec("strangle-long", "Long OTM strangle convexity"),
        ),
        diagnostic_note=(
            "Compares diffusive-implied and exact ATM straddle-implied right tails (>1.0×, >1.5×, >2.0×) "
            "against long-vol expectancy."
        ),
        is_convexity_tail_hypothesis=True,
    ),
    HypothesisSpec(
        hid="H5",
        title="Cross-earnings front-IV collapse",
        plain_english="Across earnings (-1->+1d), front-expiry IV collapses harder than back-expiry IV (benefiting short-front / long-back vega unless jump gamma & back-IV crush dominate).",
        windows=("cross",),
        primary=MechanismSpec(
            column="iv_change",
            label="Front-weighted ΔIV (iv_exit - iv_entry)",
            unit="vol_pts",
            threshold=0.0,
            expect_above=False,
            display_scale=100.0,
        ),
        secondary=(
            MechanismSpec(
                column="realized_to_straddle_implied",
                label="|spot move| / ATM straddle-implied",
                unit="ratio",
                threshold=1.0,
                expect_above=False,
                display_scale=1.0,
            ),
        ),
        instruments=(
            InstrumentSpec("calendar-call", "Long calendar: short front IV (-V_front), long back IV (+V_back), short jump gamma"),
            InstrumentSpec("calendar-put", "Long calendar: short front IV (-V_front), long back IV (+V_back), short jump gamma"),
            InstrumentSpec("calendar-straddle", "Double calendar: short front IV (-V_front), long back IV (+V_back), short jump gamma"),
        ),
        diagnostic_note=(
            "Long calendars have ∂V/∂σ_front = -Vega_front < 0 and ∂V/∂σ_back = +Vega_back > 0 — "
            "they are LONG front-IV collapse (relative to back IV) and SHORT earnings jump gamma + parallel/back-IV crush. "
            "NOTE: atm_iv_front_exit / atm_iv_back_exit are not yet exported in the matrix schema."
        ),
    ),
    HypothesisSpec(
        hid="H6",
        title="Earnings directional / skew drift",
        plain_english="Stocks systematically drift up or down before (7->2d) or across (-1->+1d) earnings.",
        windows=("pre", "cross"),
        primary=MechanismSpec(
            column="spot_ret_pct",
            label="Signed spot return (%)",
            unit="pct",
            threshold=0.0,
            expect_above=True,
            display_scale=1.0,
        ),
        instruments=(
            InstrumentSpec("vertical-call-long", "Bullish call vertical (drift > 0)", expect_above_override=True),
            InstrumentSpec("vertical-put-long", "Bearish put vertical (drift < 0)", expect_above_override=False),
        ),
        diagnostic_note="Is there real directional drift, or is P&L purely noise / surface-mark artifact?",
    ),
)


# ---------------------------------------------------------------------------
# Loading & Stage-1 hygiene filtering (parity with portfolio_lib + Rust)
# ---------------------------------------------------------------------------


def load_raw_matrix(
    path: Path | str,
    min_capital_floor: float = 50.0,
) -> pd.DataFrame:
    """Load ALL executed rows from ``cs matrix`` Parquet (zero rows dropped).

    Attaches explicit boolean Stage-1 hygiene flag columns so researchers can inspect and
    slice interactively with zero hidden filtering:
    - ``flag_cap_ge_50`` (finite ``min_capital_floor > 0`` and ``>= min_capital_floor``)
    - ``flag_no_static_arb`` (``~has_static_arb_violation``)
    - ``flag_not_0dte`` (``~is_0dte_exit``)
    - ``flag_valid_spot_timing`` (finite ``total_pnl``, ``spot_entry > 0``, ``n_legs > 0``,
      ``hold_trading_days > 0``, valid ISO8601 timestamps, ``exit_date_et >= entry_date_et``)
    - ``flag_stage1_clean`` (conjunction of all four Stage-1 flags; exact Rust parity)
    - ``flag_all_print`` (``all_print == True``)

    Also keeps ``is_clean_plot`` aliased to ``flag_stage1_clean`` and attaches derived columns
    ``unit_ret_min_cap``, ``unit_ret_cap``, ``realized_to_implied_move``,
    ``straddle_implied_move_per_share``, ``realized_to_straddle_implied``, ``iv_change_pct``,
    and ``abs_spot_ret_pct``.
    """
    p = Path(path)
    df = plib.load_matrix_for_plots(p, min_capital_floor=min_capital_floor, option_only=False)
    missing = sorted(REQUIRED_HYPOTHESIS_MATRIX_COLS - set(df.columns))
    if missing:
        raise ValueError(f"matrix({p.name}) is missing required columns for hypothesis explorer: {missing}")

    # Explicit individual boolean hygiene flags (zero rows dropped).
    pnl = pd.to_numeric(df["total_pnl"], errors="coerce").to_numpy(dtype=float)
    cap = pd.to_numeric(df["min_capital_floor"], errors="coerce").to_numpy(dtype=float)
    arb = df["has_static_arb_violation"].fillna(False).astype(bool).to_numpy(dtype=bool)
    dte0 = df["is_0dte_exit"].fillna(False).astype(bool).to_numpy(dtype=bool)
    all_print_flag = df["all_print"].fillna(False).astype(bool).to_numpy(dtype=bool)

    flag_cap_ge_50 = np.isfinite(cap) & (cap > 0.0) & (cap >= min_capital_floor)
    flag_no_static_arb = ~arb
    flag_not_0dte = ~dte0

    # Strict ISO8601 parsing + Rust `exit_date < entry_date` check in America/New_York timezone.
    entry_et = pd.to_datetime(df["entry_time"], format="ISO8601", errors="coerce", utc=True).dt.tz_convert(EASTERN_TZ)
    exit_et = pd.to_datetime(df["exit_time"], format="ISO8601", errors="coerce", utc=True).dt.tz_convert(EASTERN_TZ)
    entry_date_str = entry_et.dt.strftime("%Y-%m-%d")
    exit_date_str = exit_et.dt.strftime("%Y-%m-%d")

    flag_valid_spot_timing = (
        np.isfinite(pnl)
        & entry_et.notna().to_numpy(dtype=bool)
        & exit_et.notna().to_numpy(dtype=bool)
        & (exit_date_str >= entry_date_str).to_numpy(dtype=bool)
    )
    if "spot_entry" in df.columns:
        spot_chk = pd.to_numeric(df["spot_entry"], errors="coerce").to_numpy(dtype=float)
        flag_valid_spot_timing &= np.isfinite(spot_chk) & (spot_chk > 0.0)
    if "n_legs" in df.columns:
        n_legs_chk = pd.to_numeric(df["n_legs"], errors="coerce").to_numpy(dtype=float)
        flag_valid_spot_timing &= np.isfinite(n_legs_chk) & (n_legs_chk > 0.0)
    if "hold_trading_days" in df.columns:
        hold_chk = pd.to_numeric(df["hold_trading_days"], errors="coerce").to_numpy(dtype=float)
        flag_valid_spot_timing &= np.isfinite(hold_chk) & (hold_chk > 0.0)

    # Parity with load_matrix_for_plots + ET calendar date order check.
    flag_stage1_clean = (
        flag_cap_ge_50
        & flag_no_static_arb
        & flag_not_0dte
        & flag_valid_spot_timing
        & df["is_clean_plot"].to_numpy(dtype=bool)
    )

    df["flag_cap_ge_50"] = flag_cap_ge_50
    df["flag_no_static_arb"] = flag_no_static_arb
    df["flag_not_0dte"] = flag_not_0dte
    df["flag_valid_spot_timing"] = flag_valid_spot_timing
    df["flag_stage1_clean"] = flag_stage1_clean
    df["flag_all_print"] = all_print_flag
    df["is_clean_plot"] = flag_stage1_clean
    df["entry_date_et"] = entry_date_str
    df["exit_date_et"] = exit_date_str

    # Fractional decimal unit return on C_min:
    # - unit_ret_min_cap: computed on ALL rows with finite pnl and min_capital_floor > 0
    # - unit_ret_cap: masked to flag_stage1_clean (matches cs_rust / cs evaluate verbatim)
    unit_ret_all = np.full(len(df), np.nan, dtype=float)
    valid_div = np.isfinite(pnl) & np.isfinite(cap) & (cap > 0.0)
    unit_ret_all[valid_div] = pnl[valid_div] / cap[valid_div]
    df["unit_ret_min_cap"] = unit_ret_all

    unit_ret_clean = np.full(len(df), np.nan, dtype=float)
    unit_ret_clean[flag_stage1_clean] = pnl[flag_stage1_clean] / cap[flag_stage1_clean]
    df["unit_ret_cap"] = unit_ret_clean

    # Observable market mechanism columns (zero fallback filling).
    spot_en = pd.to_numeric(df["spot_entry"], errors="coerce").to_numpy(dtype=float)
    spot_ex = pd.to_numeric(df["spot_exit"], errors="coerce").to_numpy(dtype=float)
    em_100x = pd.to_numeric(df["expected_move_100x"], errors="coerce").to_numpy(dtype=float)
    iv_en = pd.to_numeric(df["iv_entry"], errors="coerce").to_numpy(dtype=float)
    iv_chg = pd.to_numeric(df["iv_change"], errors="coerce").to_numpy(dtype=float)
    spot_ret = pd.to_numeric(df["spot_ret_pct"], errors="coerce").to_numpy(dtype=float)
    abs_move = np.where(np.isfinite(spot_en) & np.isfinite(spot_ex), np.abs(spot_ex - spot_en), np.nan)

    # 1. Diffusive implied move ratio: |spot_exit - spot_entry| / (expected_move_100x / 100.0)
    em_per_share = em_100x / 100.0
    rti = np.full(len(df), np.nan, dtype=float)
    valid_rti = np.isfinite(abs_move) & np.isfinite(em_per_share) & (em_per_share > 0.0)
    rti[valid_rti] = abs_move[valid_rti] / em_per_share[valid_rti]
    df["realized_to_implied_move"] = rti

    # 2. Exact market-priced ATM straddle-implied move ratio (eliminates diffusive sqrt(H/252) bias):
    #    entry_net_cost is 100x dollars (positive for straddle-long debit, negative/positive abs for short).
    straddle_ref = _build_event_straddle_implied_move(df)
    df = df.merge(straddle_ref, on=["symbol", "earnings_date"], how="left")
    sim = pd.to_numeric(df["straddle_implied_move_per_share"], errors="coerce").to_numpy(dtype=float)
    rts = np.full(len(df), np.nan, dtype=float)
    valid_rts = np.isfinite(abs_move) & np.isfinite(sim) & (sim > 0.0)
    rts[valid_rts] = abs_move[valid_rts] / sim[valid_rts]
    df["realized_to_straddle_implied"] = rts

    # 3. Relative IV change & unsigned spot return.
    iv_chg_pct = np.full(len(df), np.nan, dtype=float)
    valid_iv_pct = np.isfinite(iv_chg) & np.isfinite(iv_en) & (iv_en > 0.0)
    iv_chg_pct[valid_iv_pct] = iv_chg[valid_iv_pct] / iv_en[valid_iv_pct]
    df["iv_change_pct"] = iv_chg_pct
    df["abs_spot_ret_pct"] = np.where(np.isfinite(spot_ret), np.abs(spot_ret), np.nan)
    return df


def build_events_table(
    raw_df: pd.DataFrame,
    priority: tuple[str, ...] = MECHANISM_REF_PRIORITY,
) -> pd.DataFrame:
    """Build an event-deduplicated ``(symbol, earnings_date)`` market-mechanism DataFrame.

    Prefers ``flag_stage1_clean == True`` rows first, then liquid ATM reference vehicles
    according to ``priority``, retaining zero hidden drops (every executed earnings event
    appears once with ``ref_flag_stage1_clean`` indicating reference-row cleanliness).
    """
    keep_cols = [
        "symbol",
        "earnings_date",
        "vehicle_id",
        "iv_entry",
        "iv_exit",
        "iv_change",
        "iv_change_pct",
        "spot_entry",
        "spot_exit",
        "spot_ret_pct",
        "abs_spot_ret_pct",
        "expected_move_100x",
        "straddle_implied_move_per_share",
        "realized_to_implied_move",
        "realized_to_straddle_implied",
        "atm_iv_front",
        "atm_iv_back",
        "iv_term_ratio",
        "skew_25d_front",
    ]
    opt_cols = [c for c in ("earnings_time", "entry_date_et", "exit_date_et") if c in raw_df.columns]
    avail_cols = [c for c in keep_cols + opt_cols if c in raw_df.columns]
    sub = raw_df[avail_cols].copy()

    rank_map = {vid: i for i, vid in enumerate(priority)}
    sub["_veh_rank"] = sub["vehicle_id"].map(rank_map).fillna(len(priority)).astype(int)
    if "flag_stage1_clean" in raw_df.columns:
        sub["_clean_flag"] = raw_df["flag_stage1_clean"].fillna(False).astype(bool).to_numpy()
    else:
        sub["_clean_flag"] = False
    sub["_clean_rank"] = (~sub["_clean_flag"]).astype(int)

    dedup = (
        sub.sort_values(["symbol", "earnings_date", "_clean_rank", "_veh_rank", "vehicle_id"])
        .drop_duplicates(subset=["symbol", "earnings_date"], keep="first")
        .rename(columns={"vehicle_id": "ref_vehicle_id", "_clean_flag": "ref_flag_stage1_clean"})
        .drop(columns=["_veh_rank", "_clean_rank"])
        .reset_index(drop=True)
    )
    ordered = [
        "symbol",
        "earnings_date",
        "earnings_time",
        "ref_vehicle_id",
        "ref_flag_stage1_clean",
        "iv_entry",
        "iv_exit",
        "iv_change",
        "iv_change_pct",
        "spot_entry",
        "spot_exit",
        "spot_ret_pct",
        "abs_spot_ret_pct",
        "expected_move_100x",
        "straddle_implied_move_per_share",
        "realized_to_implied_move",
        "realized_to_straddle_implied",
        "atm_iv_front",
        "atm_iv_back",
        "iv_term_ratio",
        "skew_25d_front",
    ]
    final_cols = [c for c in ordered if c in dedup.columns] + [c for c in dedup.columns if c not in ordered]
    return dedup[final_cols]


def _build_event_straddle_implied_move(df: pd.DataFrame) -> pd.DataFrame:
    """Extract deduplicated ATM straddle-implied per-share move (`|entry_net_cost| / 100.0`)."""
    strad = df.loc[df["vehicle_id"].isin(["straddle-long", "straddle-short"]), ["symbol", "earnings_date", "vehicle_id", "entry_net_cost"]].copy()
    if strad.empty:
        return pd.DataFrame(columns=["symbol", "earnings_date", "straddle_implied_move_per_share"])
    cost = pd.to_numeric(strad["entry_net_cost"], errors="coerce").to_numpy(dtype=float)
    valid = np.isfinite(cost) & (np.abs(cost) > 0.0)
    strad = strad.loc[valid].copy()
    if strad.empty:
        return pd.DataFrame(columns=["symbol", "earnings_date", "straddle_implied_move_per_share"])
    strad["straddle_implied_move_per_share"] = np.abs(pd.to_numeric(strad["entry_net_cost"], errors="coerce")) / 100.0
    strad["_rank"] = strad["vehicle_id"].map({"straddle-long": 0, "straddle-short": 1}).fillna(2).astype(int)
    dedup = (
        strad.sort_values(["symbol", "earnings_date", "_rank"])
        .drop_duplicates(subset=["symbol", "earnings_date"], keep="first")
    )
    return dedup[["symbol", "earnings_date", "straddle_implied_move_per_share"]]


def load_drop_counts(path: Path | str | None) -> dict[str, int] | None:
    """Count dropped opportunities per ``vehicle_id`` from ``cs matrix --drops-output`` JSON/Parquet."""
    if path is None:
        return None
    p = Path(path)
    if not p.exists():
        return None
    counts: dict[str, int] = {}
    if p.suffix.lower() == ".parquet":
        ddf = pd.read_parquet(p, columns=["vehicle_id"])
        for vid, cnt in ddf["vehicle_id"].value_counts(dropna=True).items():
            counts[str(vid)] = int(cnt)
    else:
        with p.open("r", encoding="utf-8") as fh:
            rows = json.load(fh)
        for row in rows:
            vid = row.get("vehicle_id")
            if vid is not None:
                counts[str(vid)] = counts.get(str(vid), 0) + 1
    return counts


def deduplicate_events_table(
    df: pd.DataFrame,
    metric_col: str,
    priority: tuple[str, ...] = MECHANISM_REF_PRIORITY,
) -> tuple[pd.DataFrame, dict[str, int]]:
    """Deduplicate mechanism series strictly by ``(symbol, earnings_date)``.

    Returns a DataFrame with columns ``['symbol', 'earnings_date', '_mech_ref_val']`` and
    reference vehicle counts so both Table 1/Panel A and Table 3/Panel C join onto the
    **exact same** underlying event series.
    """
    if metric_col not in df.columns:
        raise ValueError(f"Column {metric_col!r} not present in matrix DataFrame")

    vals = pd.to_numeric(df[metric_col], errors="coerce").to_numpy(dtype=float)
    finite = df.loc[np.isfinite(vals), ["symbol", "earnings_date", "vehicle_id", metric_col]].copy()
    if finite.empty:
        return pd.DataFrame(columns=["symbol", "earnings_date", "_mech_ref_val"]), {}

    finite[metric_col] = pd.to_numeric(finite[metric_col], errors="coerce")
    rank_map = {vid: i for i, vid in enumerate(priority)}
    finite["_veh_rank"] = finite["vehicle_id"].map(rank_map).fillna(len(priority)).astype(int)
    dedup = (
        finite.sort_values(["symbol", "earnings_date", "_veh_rank", "vehicle_id"])
        .drop_duplicates(subset=["symbol", "earnings_date"], keep="first")
    )
    ref_counts = {str(k): int(v) for k, v in dedup["vehicle_id"].value_counts().items()}
    out = dedup[["symbol", "earnings_date", metric_col]].rename(columns={metric_col: "_mech_ref_val"}).reset_index(drop=True)
    return out, ref_counts


# ---------------------------------------------------------------------------
# Rust cs_rust FFI wrappers (all statistics computed natively in Rust)
# ---------------------------------------------------------------------------


def compute_window_cross_trial_stats(
    df: pd.DataFrame,
    stage1_clean_only: bool = True,
) -> tuple[int, float | None, dict[str, float | None]]:
    """Compute cross-trial SR variance grouped by ``(signal_name, vehicle_id)`` via ``cs_rust``."""
    sub = df[df["is_clean_plot"]] if stage1_clean_only else df
    ret_col = "unit_ret_cap" if stage1_clean_only else "unit_ret_min_cap"
    per_vehicle_sr: dict[str, float | None] = {}
    sharpes: list[float | None] = []
    for (sig, vid), grp in sub.groupby(["signal_name", "vehicle_id"], sort=True):
        rets = grp[ret_col].to_numpy(dtype=float)
        rets = rets[np.isfinite(rets)].tolist()
        if not rets:
            continue
        dist = cs_rust.py_return_distribution(rets)
        key = str(vid) if sub["signal_name"].nunique(dropna=True) <= 1 else f"{sig}:{vid}"
        per_vehicle_sr[key] = dist.per_trade_sharpe
        sharpes.append(dist.per_trade_sharpe)
    sr_var = cs_rust.py_cross_trial_sr_variance(sharpes)
    return len(sharpes), sr_var, per_vehicle_sr


def _compute_unconditional_stats(
    sub: pd.DataFrame,
    trial_count: int,
    sr_var: float | None,
    with_cost_stress: bool,
    ret_col: str = "unit_ret_cap",
) -> tuple[dict[str, Any] | None, dict[str, Any] | None, dict[str, Any] | None]:
    """Compute unconditional return dist, date-clustered inference, and optional cost-stress via ``cs_rust``."""
    if sub.empty:
        return None, None, None
    rets = sub[ret_col].to_numpy(dtype=float)
    ok = np.isfinite(rets)
    sub_ok = sub.loc[ok]
    if sub_ok.empty:
        return None, None, None

    rets_list = rets[ok].tolist()
    entries = sub_ok["entry_date_et"].astype(str).tolist()
    exits = sub_ok["exit_date_et"].astype(str).tolist()

    payoff_dict = cs_rust.py_return_distribution(rets_list).to_dict()
    inf_dict = cs_rust.py_date_clustered_inference(
        values=rets_list,
        entry_dates=entries,
        exit_dates=exits,
        trial_count=trial_count,
        sr_variance_across_trials=sr_var,
    ).to_dict()

    cost_dict: dict[str, Any] | None = None
    if with_cost_stress:
        net_pnls = pd.to_numeric(sub_ok["total_pnl"], errors="coerce").to_numpy(dtype=float)
        costs = pd.to_numeric(sub_ok["trading_costs"], errors="coerce").to_numpy(dtype=float)
        caps = pd.to_numeric(sub_ok["min_capital_floor"], errors="coerce").to_numpy(dtype=float)
        n_legs_f = pd.to_numeric(sub_ok["n_legs"], errors="coerce").to_numpy(dtype=float)
        gross_en_arr = pd.to_numeric(sub_ok["gross_leg_premium_entry"], errors="coerce").to_numpy(dtype=float)
        gross_ex_arr = pd.to_numeric(sub_ok["gross_leg_premium_exit"], errors="coerce").to_numpy(dtype=float)

        cost_ok = (
            np.isfinite(net_pnls)
            & np.isfinite(costs)
            & (costs >= 0.0)
            & np.isfinite(caps)
            & (caps > 0.0)
            & np.isfinite(n_legs_f)
            & (n_legs_f > 0.0)
        )
        if np.any(cost_ok):
            idx = np.flatnonzero(cost_ok)
            report = cs_rust.py_cost_stress_report(
                net_pnls=[float(net_pnls[i]) for i in idx],
                trading_costs=[float(costs[i]) for i in idx],
                min_capitals=[float(caps[i]) for i in idx],
                n_legs=[int(round(n_legs_f[i])) for i in idx],
                gross_entry_premiums=[float(gross_en_arr[i]) if np.isfinite(gross_en_arr[i]) else None for i in idx],
                gross_exit_premiums=[float(gross_ex_arr[i]) if np.isfinite(gross_ex_arr[i]) else None for i in idx],
                half_spread_pcts=COST_HS_PCTS,
                commission_per_leg_side=DEFAULT_COMM_PER_LEG_SIDE,
            )
            cost_dict = report.to_dict()

    return payoff_dict, inf_dict, cost_dict


def _greek_means(sub: pd.DataFrame) -> dict[str, float | None]:
    cols = ("delta_pnl", "gamma_pnl", "theta_pnl", "vega_pnl", "unexplained_pnl")
    out: dict[str, float | None] = {}
    if sub.empty:
        for c in cols:
            out[c] = None
        out["has_daily_attr_pct"] = None
        return out
    for c in cols:
        if c not in sub.columns:
            out[c] = None
            continue
        arr = pd.to_numeric(sub[c], errors="coerce").to_numpy(dtype=float)
        fin = arr[np.isfinite(arr)]
        out[c] = float(np.mean(fin)) if len(fin) else None
    if "has_daily_attr" in sub.columns:
        flags = sub["has_daily_attr"].fillna(False).astype(bool).to_numpy()
        out["has_daily_attr_pct"] = float(100.0 * np.mean(flags))
    else:
        out["has_daily_attr_pct"] = None
    return out


def classify_verdict(
    spec: HypothesisSpec,
    primary_fired_rate: float | None,
    secondary_fired_rates: dict[str, float | None],
    mean_ret: float | None,
    be_hs: float | None,
    pure_print_mean: float | None,
) -> str:
    """Transparent, rule-based plain-English verdict for one ``(hypothesis, instrument)``."""
    if mean_ret is None or not math.isfinite(mean_ret):
        return "Insufficient Data"

    capturable = (
        mean_ret > 0.0
        and be_hs is not None
        and math.isfinite(be_hs)
        and be_hs >= VERDICT_MIN_CAPTURABLE_BE_HS
        and pure_print_mean is not None
        and math.isfinite(pure_print_mean)
        and pure_print_mean > 0.0
    )

    min_rate = VERDICT_TAIL_MIN_FIRED_RATE if spec.is_convexity_tail_hypothesis else VERDICT_MECH_MIN_FIRED_RATE
    primary_true = primary_fired_rate is not None and primary_fired_rate >= min_rate
    confirm_rates = [
        secondary_fired_rates[col]
        for col in spec.confirm_secondary_columns
        if col in secondary_fired_rates and secondary_fired_rates[col] is not None
    ]
    secondary_confirmed = any(r >= min_rate for r in confirm_rates)
    mech_true = primary_true or secondary_confirmed

    if not mech_true:
        if capturable:
            return "Mechanism False — Yet Capturable?"
        return "Mechanism False (Jumps Too Rare/Small)" if spec.is_convexity_tail_hypothesis else "Mechanism False"

    qualifier = " [2nd-confirmed]" if (not primary_true and secondary_confirmed) else ""
    if capturable:
        return f"Mechanism True{qualifier} & Capturable (>1% hs + PP)"
    if mean_ret > 0.0:
        return f"Mechanism True{qualifier} — Marginal/Gross Only (<1% hs)"
    return f"Mechanism True{qualifier} — Payoff Eaten"


def _rung_by_label(cost_dict: dict[str, Any] | None, label: str) -> dict[str, Any] | None:
    if not cost_dict:
        return None
    for r in cost_dict.get("rungs", []):
        if r["label"] == label:
            return r
    return None


@dataclass
class MechanismResult:
    spec: MechanismSpec
    dist: dict[str, Any] | None
    ref_counts: dict[str, int]
    raw_values: np.ndarray
    ref_table: pd.DataFrame
    tail_stats: dict[float, dict[str, Any]] = field(default_factory=dict)


@dataclass
class InstrumentResult:
    hid: str
    window: str
    universe: str
    vehicle_id: str
    role_note: str
    expect_above: bool
    total_executed: int
    dropped_n: int | None
    opportunities_n: int | None
    fill_rate_pct: float | None
    clean_n: int
    mech_missing_n: int
    pure_print_n: int
    # Unconditional ALL-clean stats (exact parity with Rust `cs evaluate`).
    payoff_clean: dict[str, Any]
    inference_clean: dict[str, Any]
    cost_stress: dict[str, Any] | None
    # Unconditional ALL-clean pure-print stats (`all_print == True`).
    payoff_pure_print: dict[str, Any] | None
    inference_pure_print: dict[str, Any] | None
    # Conditional mechanism→payoff evaluation (joined on deduplicated event reference series).
    eval_cond: dict[str, Any] | None
    greeks_all: dict[str, float | None]
    greeks_fired: dict[str, float | None]
    greeks_failed: dict[str, float | None]
    verdict: str


@dataclass
class HypothesisWindowResult:
    spec: HypothesisSpec
    window: str
    universe: str
    primary_mech: MechanismResult
    secondary_mechs: list[MechanismResult]
    instruments: list[InstrumentResult]
    trial_count: int
    sr_variance: float | None


def evaluate_hypothesis_window(
    df: pd.DataFrame,
    spec: HypothesisSpec,
    window: str,
    universe: str,
    drops_counts: dict[str, int] | None = None,
    trial_count: int = 1,
    sr_variance: float | None = None,
    stage1_clean_only: bool = True,
) -> HypothesisWindowResult:
    """Evaluate one hypothesis on one window (`pre` or `cross`) using ``cs_rust`` exclusively."""
    if drops_counts is not None and df["signal_name"].nunique(dropna=True) > 1:
        raise ValueError(
            "Cannot attribute --drops counts to a multi-signal matrix "
            f"({df['signal_name'].nunique(dropna=True)} signals found); pass one signal per window."
        )

    clean_df = df[df["is_clean_plot"]] if stage1_clean_only else df
    ret_col = "unit_ret_cap" if stage1_clean_only else "unit_ret_min_cap"

    def _run_mech(mspec: MechanismSpec) -> MechanismResult:
        ref_tbl, ref_counts = deduplicate_events_table(clean_df, mspec.column)
        arr = ref_tbl["_mech_ref_val"].to_numpy(dtype=float) if not ref_tbl.empty else np.array([], dtype=float)
        if arr.size == 0:
            return MechanismResult(spec=mspec, dist=None, ref_counts=ref_counts, raw_values=arr, ref_table=ref_tbl, tail_stats={})
        dist = cs_rust.py_mechanism_distribution(arr.tolist(), mspec.threshold).to_dict()
        tails: dict[float, dict[str, Any]] = {}
        for th in mspec.extra_tail_thresholds:
            tails[th] = cs_rust.py_mechanism_distribution(arr.tolist(), th).to_dict()
        return MechanismResult(spec=mspec, dist=dist, ref_counts=ref_counts, raw_values=arr, ref_table=ref_tbl, tail_stats=tails)

    primary_mech = _run_mech(spec.primary)
    secondary_mechs = [_run_mech(s) for s in spec.secondary]
    secondary_fired_rates: dict[str, float | None] = {}
    for sm in secondary_mechs:
        if sm.dist is None:
            secondary_fired_rates[sm.spec.column] = None
        else:
            secondary_fired_rates[sm.spec.column] = float(
                sm.dist["pct_above"] if sm.spec.expect_above else sm.dist["pct_below"]
            )

    inst_results: list[InstrumentResult] = []
    for inst in spec.instruments:
        expect_above = (
            inst.expect_above_override
            if inst.expect_above_override is not None
            else spec.primary.expect_above
        )
        veh_all = df[df["vehicle_id"] == inst.vehicle_id]
        total_exec = int(len(veh_all))
        dropped_n = drops_counts.get(inst.vehicle_id, 0) if drops_counts is not None else None
        opportunities_n = (total_exec + dropped_n) if dropped_n is not None else None
        fill_rate_pct = (
            (100.0 * total_exec / opportunities_n)
            if (opportunities_n is not None and opportunities_n > 0)
            else None
        )

        # 1. Unconditional stats (Stage-1 clean when stage1_clean_only=True; exact cs evaluate parity).
        veh_clean = clean_df[clean_df["vehicle_id"] == inst.vehicle_id]
        payoff_clean, inf_clean, cost_stress = _compute_unconditional_stats(
            veh_clean, trial_count, sr_variance, with_cost_stress=True, ret_col=ret_col
        )
        if payoff_clean is None or inf_clean is None:
            continue

        # 2. Unconditional pure-print stats (same subset for distribution + inference).
        veh_pp = veh_clean[veh_clean["all_print"].fillna(False).astype(bool)]
        payoff_pp, inf_pp, _ = _compute_unconditional_stats(
            veh_pp, trial_count, sr_variance, with_cost_stress=False, ret_col=ret_col
        )

        # 3. Conditional mechanism→payoff evaluation joined onto event-level reference mechanism series.
        eval_cond: dict[str, Any] | None = None
        greeks_fired = _greek_means(pd.DataFrame())
        greeks_failed = _greek_means(pd.DataFrame())
        mech_missing_n = int(payoff_clean["n"])

        if not primary_mech.ref_table.empty and not veh_clean.empty:
            joined = veh_clean.merge(primary_mech.ref_table, on=["symbol", "earnings_date"], how="left")
            mv_arr = pd.to_numeric(joined["_mech_ref_val"], errors="coerce").to_numpy(dtype=float)
            rv_arr = pd.to_numeric(joined[ret_col], errors="coerce").to_numpy(dtype=float)
            ok_mask = np.isfinite(mv_arr) & np.isfinite(rv_arr)
            cond_sub = joined.loc[ok_mask]
            if not cond_sub.empty:
                mv_ok = mv_arr[ok_mask]
                eval_cond = cs_rust.py_evaluate_hypothesis(
                    mechanism_values=mv_ok.tolist(),
                    returns=rv_arr[ok_mask].tolist(),
                    entry_dates=cond_sub["entry_date_et"].astype(str).tolist(),
                    exit_dates=cond_sub["exit_date_et"].astype(str).tolist(),
                    threshold=spec.primary.threshold,
                    expect_above=expect_above,
                    trial_count=trial_count,
                    sr_variance_across_trials=sr_variance,
                ).to_dict()
                fired_mask = (mv_ok > spec.primary.threshold) if expect_above else (mv_ok < spec.primary.threshold)
                failed_mask = ~fired_mask
                greeks_fired = _greek_means(cond_sub.loc[fired_mask])
                greeks_failed = _greek_means(cond_sub.loc[failed_mask])
                mech_missing_n = int(payoff_clean["n"]) - int(eval_cond["fired_n"] + eval_cond["failed_n"])

        primary_fired_rate: float | None = None
        if primary_mech.dist is not None:
            primary_fired_rate = float(
                primary_mech.dist["pct_above"] if expect_above else primary_mech.dist["pct_below"]
            )
        be_hs = cost_stress["breakeven_half_spread_pct"] if cost_stress else None
        pp_mean = payoff_pp["mean"] if payoff_pp else None
        verdict = classify_verdict(
            spec=spec,
            primary_fired_rate=primary_fired_rate,
            secondary_fired_rates=secondary_fired_rates,
            mean_ret=payoff_clean["mean"],
            be_hs=be_hs,
            pure_print_mean=pp_mean,
        )

        inst_results.append(
            InstrumentResult(
                hid=spec.hid,
                window=window,
                universe=universe,
                vehicle_id=inst.vehicle_id,
                role_note=inst.role_note,
                expect_above=expect_above,
                total_executed=total_exec,
                dropped_n=dropped_n,
                opportunities_n=opportunities_n,
                fill_rate_pct=fill_rate_pct,
                clean_n=int(payoff_clean["n"]),
                mech_missing_n=mech_missing_n,
                pure_print_n=int(payoff_pp["n"]) if payoff_pp else 0,
                payoff_clean=payoff_clean,
                inference_clean=inf_clean,
                cost_stress=cost_stress,
                payoff_pure_print=payoff_pp,
                inference_pure_print=inf_pp,
                eval_cond=eval_cond,
                greeks_all=_greek_means(veh_clean),
                greeks_fired=greeks_fired,
                greeks_failed=greeks_failed,
                verdict=verdict,
            )
        )

    return HypothesisWindowResult(
        spec=spec,
        window=window,
        universe=universe,
        primary_mech=primary_mech,
        secondary_mechs=secondary_mechs,
        instruments=inst_results,
        trial_count=trial_count,
        sr_variance=sr_variance,
    )


def _assert_close_or_both_none(
    actual: float | None,
    expected: float | None,
    field: str,
    context: str,
    atol: float = PARITY_ATOL,
) -> float:
    a_miss = actual is None or (isinstance(actual, float) and not math.isfinite(actual))
    e_miss = expected is None or (isinstance(expected, float) and not math.isfinite(expected))
    if a_miss and e_miss:
        return 0.0
    assert not (a_miss ^ e_miss), f"Parity mismatch on {context}.{field}: ffi={actual!r} vs cli={expected!r}"
    diff = abs(float(actual) - float(expected))
    assert diff <= atol, f"Parity mismatch on {context}.{field}: ffi={actual!r} vs cli={expected!r} (diff={diff:.3e} > {atol:.1e})"
    return diff


def verify_cli_ffi_parity(
    results: list[HypothesisWindowResult],
    eval_summaries: dict[str, pd.DataFrame | None],
    label: str,
    atol: float = PARITY_ATOL,
) -> pd.DataFrame:
    """Strictly assert 1:1 parity between ``evaluate_hypothesis_window`` and ``cs evaluate`` Parquet."""
    inst_by_win_vid: dict[tuple[str, str], InstrumentResult] = {}
    for res in results:
        for ir in res.instruments:
            inst_by_win_vid[(ir.window, ir.vehicle_id)] = ir

    rows: list[dict[str, Any]] = []
    for win, es in sorted(eval_summaries.items()):
        if es is None or es.empty:
            continue
        checked = 0
        max_diffs: dict[str, float] = {
            "mean_ret": 0.0,
            "mean_win": 0.0,
            "mean_loss": 0.0,
            "payoff_ratio": 0.0,
            "t_cl": 0.0,
            "dsr": 0.0,
            "be_hs": 0.0,
            "pp_mean": 0.0,
        }
        for _, row in es.iterrows():
            vid = str(row["vehicle_id"])
            ir = inst_by_win_vid.get((win, vid))
            assert ir is not None, f"Parity error [{label}|{win}]: vehicle {vid!r} missing from hypothesis results"
            ctx = f"{label}|{win}|{vid}"
            p = ir.payoff_clean
            inf = ir.inference_clean
            pp = ir.payoff_pure_print
            be_hs = ir.cost_stress["breakeven_half_spread_pct"] if ir.cost_stress else None

            assert ir.clean_n == int(row["clean_trades"]), f"clean_n mismatch on {ctx}: ffi={ir.clean_n} vs cli={int(row['clean_trades'])}"
            assert p["win_n"] == int(row["win_n"]), f"win_n mismatch on {ctx}: ffi={p['win_n']} vs cli={int(row['win_n'])}"
            assert p["loss_n"] == int(row["loss_n"]), f"loss_n mismatch on {ctx}: ffi={p['loss_n']} vs cli={int(row['loss_n'])}"

            pairs = [
                ("mean_ret", p["mean"], row.get("mean_ret")),
                ("mean_win", p["mean_win"], row.get("mean_win")),
                ("mean_loss", p["mean_loss"], row.get("mean_loss")),
                ("payoff_ratio", p["payoff_ratio"], row.get("payoff_ratio")),
                ("t_cl", inf["date_clustered_t_stat"], row.get("date_clustered_t_stat")),
                ("dsr", inf["dsr"], row.get("dsr")),
                ("be_hs", be_hs, row.get("breakeven_half_spread_pct")),
                ("pp_mean", pp["mean"] if pp else None, row.get("pure_print_mean_ret")),
            ]
            for name, act, exp in pairs:
                exp_val = None if (exp is None or pd.isna(exp)) else float(exp)
                d = _assert_close_or_both_none(act, exp_val, name, ctx, atol=atol)
                max_diffs[name] = max(max_diffs[name], d)
            checked += 1

        rows.append(
            {
                "Universe": label,
                "Window": win,
                "Checked": checked,
                "max|mean|": f"{max_diffs['mean_ret']:.2e}",
                "max|mean_win|": f"{max_diffs['mean_win']:.2e}",
                "max|mean_loss|": f"{max_diffs['mean_loss']:.2e}",
                "max|payoff_r|": f"{max_diffs['payoff_ratio']:.2e}",
                "max|t(cl)|": f"{max_diffs['t_cl']:.2e}",
                "max|dsr|": f"{max_diffs['dsr']:.2e}",
                "max|be_hs|": f"{max_diffs['be_hs']:.2e}",
                "max|pp_mean|": f"{max_diffs['pp_mean']:.2e}",
                "n/w/l mismatches": 0,
            }
        )
    return pd.DataFrame(rows)


# ---------------------------------------------------------------------------
# Table formatters
# ---------------------------------------------------------------------------


def _pct_s(v: float | None, signed: bool = True, digits: int = 2) -> str:
    if v is None or not math.isfinite(v):
        return "n/a"
    fmt = f"{{:{'+' if signed else ''}.{digits}f}}%"
    return fmt.format(v * 100.0)


def _num_s(v: float | None, digits: int = 2) -> str:
    if v is None or not math.isfinite(v):
        return "n/a"
    return f"{v:.{digits}f}"


def _usd_s(v: float | None) -> str:
    if v is None or not math.isfinite(v):
        return "n/a"
    return f"${v:+,.2f}"


def format_mechanism_table(res: HypothesisWindowResult) -> pd.DataFrame:
    """Event-deduplicated market mechanism distribution table (primary + secondary + tails)."""
    rows: list[dict[str, Any]] = []
    for kind, mr in [("primary", res.primary_mech)] + [("secondary", m) for m in res.secondary_mechs]:
        d = mr.dist
        s = mr.spec
        if d is None:
            rows.append(
                {
                    "Role": kind,
                    "Mechanism": s.label,
                    "n_events": 0,
                    "Rule": "n/a",
                    "% Fired": "n/a",
                    "Mean": "n/a",
                    "Median": "n/a",
                    "Mean(>th)": "n/a",
                    "Mean(<th)": "n/a",
                    "p5": "n/a",
                    "p25": "n/a",
                    "p75": "n/a",
                    "p95": "n/a",
                }
            )
            continue
        q = d["quantiles"]
        fired_pct = d["pct_above"] if s.expect_above else d["pct_below"]
        dir_sym = ">" if s.expect_above else "<"
        rows.append(
            {
                "Role": kind,
                "Mechanism": s.label,
                "n_events": int(d["n"]),
                "Rule": f"{dir_sym} {s.fmt_val(s.threshold, signed=False)}",
                "% Fired": f"{fired_pct * 100.0:.1f}%",
                "Mean": s.fmt_val(d["mean"]),
                "Median": s.fmt_val(d["median"]),
                "Mean(>th)": s.fmt_val(d["mean_above"]),
                "Mean(<th)": s.fmt_val(d["mean_below"]),
                "p5": s.fmt_val(q["p5"]),
                "p25": s.fmt_val(q["p25"]),
                "p75": s.fmt_val(q["p75"]),
                "p95": s.fmt_val(q["p95"]),
            }
        )
        for th, td in sorted(mr.tail_stats.items()):
            th_label = s.fmt_val(th, signed=False)
            rows.append(
                {
                    "Role": f"tail>{th_label}",
                    "Mechanism": s.label,
                    "n_events": int(td["n"]),
                    "Rule": f"> {th_label}",
                    "% Fired": f"{td['pct_above'] * 100.0:.1f}%",
                    "Mean": s.fmt_val(td["mean"]),
                    "Median": s.fmt_val(td["median"]),
                    "Mean(>th)": s.fmt_val(td["mean_above"]),
                    "Mean(<th)": s.fmt_val(td["mean_below"]),
                    "p5": s.fmt_val(td["quantiles"]["p5"]),
                    "p25": s.fmt_val(td["quantiles"]["p25"]),
                    "p75": s.fmt_val(td["quantiles"]["p75"]),
                    "p95": s.fmt_val(td["quantiles"]["p95"]),
                }
            )
    return pd.DataFrame(rows)


def format_payoff_table(res: HypothesisWindowResult) -> pd.DataFrame:
    """Unconditional ALL-clean win/loss & return distribution table on $C_{\\min}$ (via ``cs_rust``)."""
    rows: list[dict[str, Any]] = []
    for ir in res.instruments:
        p = ir.payoff_clean
        inf = ir.inference_clean
        pp = ir.payoff_pure_print
        pp_inf = ir.inference_pure_print
        be_hs = ir.cost_stress["breakeven_half_spread_pct"] if ir.cost_stress else None
        r1 = _rung_by_label(ir.cost_stress, "comm_0.65_hs_1pct")
        rows.append(
            {
                "Vehicle": ir.vehicle_id,
                "Clean": ir.clean_n,
                "Opp": ir.opportunities_n if ir.opportunities_n is not None else "n/a",
                "Fill%": f"{ir.fill_rate_pct:.1f}%" if ir.fill_rate_pct is not None else "n/a",
                "PP_n": ir.pure_print_n,
                "Win/Loss/Flat": f"{p['win_n']}/{p['loss_n']}/{p['flat_n']}",
                "Win%": _pct_s(p["win_rate"], signed=False, digits=1),
                "Loss%": _pct_s(p["loss_rate"], signed=False, digits=1),
                "MeanWin%": _pct_s(p["mean_win"], signed=True),
                "MeanLoss%": _pct_s(p["mean_loss"], signed=True),
                "MedWin%": _pct_s(p["median_win"], signed=True),
                "MedLoss%": _pct_s(p["median_loss"], signed=True),
                "PayoffR": _num_s(p["payoff_ratio"]),
                "G2P": _num_s(p["gain_to_pain"]),
                "Mean%": _pct_s(p["mean"], signed=True),
                "Med%": _pct_s(p["median"], signed=True),
                "Skew": _num_s(p["skewness"]),
                "ExKurt": _num_s(p["excess_kurtosis"]),
                "CVaR95 Loss%": _pct_s(p["cvar_95"], signed=False),
                "t(cl)": _num_s(inf["date_clustered_t_stat"]),
                "PSR": _num_s(inf["psr_vs_zero"]),
                "DSR": _num_s(inf["dsr"]),
                "BE hs%": _pct_s(be_hs, signed=True),
                "+1%hs%": _pct_s(r1["mean_return"] if r1 else None, signed=True),
                "PP Mean%": _pct_s(pp["mean"] if pp else None, signed=True),
                "PP t(cl)": _num_s(pp_inf["date_clustered_t_stat"] if pp_inf else None),
            }
        )
    return pd.DataFrame(rows)


def format_cost_stress_table(res: HypothesisWindowResult) -> pd.DataFrame:
    """Cost-stress ladder & breakeven table from ``cs_rust.py_cost_stress_report``."""
    rows: list[dict[str, Any]] = []
    for ir in res.instruments:
        cs = ir.cost_stress
        if not cs:
            continue
        row: dict[str, Any] = {
            "Vehicle": ir.vehicle_id,
            "BE hs%": _pct_s(cs["breakeven_half_spread_pct"], signed=True),
            "BE $/leg": _usd_s(cs["breakeven_dollars_per_leg_side"]),
        }
        for r in cs["rungs"]:
            lbl = r["label"]
            short = {
                "gross": "Gross",
                "comm_0.65": "$0.65",
                "comm_0.65_hs_1pct": "+1%hs",
                "comm_0.65_hs_2pct": "+2%hs",
                "comm_0.65_hs_5pct": "+5%hs",
            }.get(lbl, lbl)
            row[f"{short} Mean"] = _pct_s(r["mean_return"], signed=True)
            if lbl in ("gross", "comm_0.65_hs_1pct"):
                row[f"{short} Win%"] = _pct_s(r["win_rate"], signed=False, digits=1)
        rows.append(row)
    return pd.DataFrame(rows)


def format_conditional_payoff_table(
    res: HypothesisWindowResult,
    include_verdict: bool = False,
) -> pd.DataFrame:
    """Conditional payoff (fired vs. failed + spread) on event-aligned reference mechanism."""
    rows: list[dict[str, Any]] = []
    rule_prefix = res.primary_mech.spec.fmt_val(res.primary_mech.spec.threshold, signed=False)
    for ir in res.instruments:
        ec = ir.eval_cond
        if ec is None:
            row: dict[str, Any] = {
                "Vehicle": ir.vehicle_id,
                "Rule": (">" if ir.expect_above else "<") + rule_prefix,
                "Fired n": 0,
                "Failed n": 0,
                "Miss n": ir.mech_missing_n,
                "Fired%": "n/a",
                "Ret|Fired": "n/a",
                "Win|Fired": "n/a",
                "Ret|Failed": "n/a",
                "Win|Failed": "n/a",
                "Δ(F-X)": "n/a",
            }
            if include_verdict:
                row["Verdict"] = ir.verdict
            rows.append(row)
            continue
        pf = ec["payoff_when_fired"]
        px = ec["payoff_when_failed"]
        rf = pf["mean"] if pf else None
        rx = px["mean"] if px else None
        diff_fx = (rf - rx) if (rf is not None and rx is not None and math.isfinite(rf) and math.isfinite(rx)) else None
        row = {
            "Vehicle": ir.vehicle_id,
            "Rule": (">" if ir.expect_above else "<") + rule_prefix,
            "Fired n": ec["fired_n"],
            "Failed n": ec["failed_n"],
            "Miss n": ir.mech_missing_n,
            "Fired%": _pct_s(ec["fired_rate"], signed=False, digits=1),
            "Ret|Fired": _pct_s(rf, signed=True),
            "Win|Fired": _pct_s(pf["win_rate"] if pf else None, signed=False, digits=1),
            "Ret|Failed": _pct_s(rx, signed=True),
            "Win|Failed": _pct_s(px["win_rate"] if px else None, signed=False, digits=1),
            "Δ(F-X)": _pct_s(diff_fx, signed=True),
        }
        if include_verdict:
            row["Verdict"] = ir.verdict
        rows.append(row)
    return pd.DataFrame(rows)


def format_conditional_greek_table(res: HypothesisWindowResult) -> pd.DataFrame:
    """Mean overall and Fired-vs-Failed conditional Greek P&L attribution ($/trade)."""
    rows: list[dict[str, Any]] = []
    for ir in res.instruments:
        ga = ir.greeks_all
        gf = ir.greeks_fired
        gx = ir.greeks_failed
        rows.append(
            {
                "Vehicle": ir.vehicle_id,
                "DailyAttr%": f"{ga['has_daily_attr_pct']:.1f}%" if ga["has_daily_attr_pct"] is not None else "n/a",
                "Delta$": _usd_s(ga["delta_pnl"]),
                "Gamma$": _usd_s(ga["gamma_pnl"]),
                "Theta$": _usd_s(ga["theta_pnl"]),
                "Vega$": _usd_s(ga["vega_pnl"]),
                "Unexp$": _usd_s(ga["unexplained_pnl"]),
                "Vega|Fired": _usd_s(gf["vega_pnl"]),
                "Vega|Failed": _usd_s(gx["vega_pnl"]),
                "Theta|Fired": _usd_s(gf["theta_pnl"]),
                "Gamma|Fired": _usd_s(gf["gamma_pnl"]),
                "Unexp|Fired": _usd_s(gf["unexplained_pnl"]),
            }
        )
    return pd.DataFrame(rows)


def build_summary_facts_table(all_results: list[HypothesisWindowResult]) -> pd.DataFrame:
    """Pure numeric facts table across H1-H6 with zero editorialized verdict labels.

    Percentages are stored on a 0-100 scale (e.g., ``54.2`` for ``54.2%``).
    Missing values are ``np.nan``.
    """

    def _pct_num(v: float | None) -> float:
        return float(v * 100.0) if (v is not None and math.isfinite(v)) else np.nan

    def _flt(v: float | None) -> float:
        return float(v) if (v is not None and math.isfinite(v)) else np.nan

    rows: list[dict[str, Any]] = []
    for res in all_results:
        n_events = int(res.primary_mech.dist["n"]) if res.primary_mech.dist is not None else 0
        sec_rates: dict[str, float | None] = {
            sm.spec.column: (sm.dist["pct_above"] if sm.spec.expect_above else sm.dist["pct_below"]) if sm.dist else None
            for sm in res.secondary_mechs
        }
        strad_rate = sec_rates.get("realized_to_straddle_implied")
        crush_rate = sec_rates.get("iv_change")
        for ir in res.instruments:
            p = ir.payoff_clean
            inf = ir.inference_clean
            pp = ir.payoff_pure_print
            pp_inf = ir.inference_pure_print
            be_hs = ir.cost_stress["breakeven_half_spread_pct"] if ir.cost_stress else None
            r1 = _rung_by_label(ir.cost_stress, "comm_0.65_hs_1pct")
            ev_fired = (
                (res.primary_mech.dist["pct_above"] if ir.expect_above else res.primary_mech.dist["pct_below"])
                if res.primary_mech.dist is not None
                else None
            )
            ec = ir.eval_cond
            rf = ec["payoff_when_fired"]["mean"] if (ec and ec["payoff_when_fired"]) else None
            rx = ec["payoff_when_failed"]["mean"] if (ec and ec["payoff_when_failed"]) else None
            diff_fx = (rf - rx) if (rf is not None and rx is not None and math.isfinite(rf) and math.isfinite(rx)) else None
            rows.append(
                {
                    "universe": res.universe,
                    "hypothesis": res.spec.hid,
                    "window": res.window,
                    "vehicle_id": ir.vehicle_id,
                    "n_events": n_events,
                    "mech_fired_pct": _pct_num(ev_fired),
                    "strad_fired_pct": _pct_num(strad_rate) if res.spec.hid in ("H3", "H4") else np.nan,
                    "iv_crush_pct": _pct_num(crush_rate) if res.spec.hid == "H3" else np.nan,
                    "clean_n": int(ir.clean_n),
                    "total_n": int(ir.total_executed),
                    "fill_pct": _flt(ir.fill_rate_pct),
                    "win_pct": _pct_num(p["win_rate"]),
                    "loss_pct": _pct_num(p["loss_rate"]),
                    "mean_win_pct": _pct_num(p["mean_win"]),
                    "mean_loss_pct": _pct_num(p["mean_loss"]),
                    "payoff_ratio": _flt(p["payoff_ratio"]),
                    "mean_ret_pct": _pct_num(p["mean"]),
                    "median_ret_pct": _pct_num(p["median"]),
                    "skew": _flt(p["skewness"]),
                    "cvar95_loss_pct": _pct_num(p["cvar_95"]),
                    "t_cl": _flt(inf["date_clustered_t_stat"]),
                    "dsr": _flt(inf["dsr"]),
                    "be_hs_pct": _pct_num(be_hs),
                    "ret_1pct_hs": _pct_num(r1["mean_return"] if r1 else None),
                    "pp_mean_pct": _pct_num(pp["mean"] if pp else None),
                    "pp_t_cl": _flt(pp_inf["date_clustered_t_stat"] if pp_inf else None),
                    "ret_when_fired": _pct_num(rf),
                    "ret_when_failed": _pct_num(rx),
                    "delta_fired_vs_failed": _pct_num(diff_fx),
                }
            )
    return pd.DataFrame(rows)


def format_verdict_table(all_results: list[HypothesisWindowResult]) -> pd.DataFrame:
    """Flat summary table across all hypotheses, windows, and instruments."""
    rows: list[dict[str, Any]] = []
    for res in all_results:
        sec_rates: dict[str, float | None] = {
            sm.spec.column: (sm.dist["pct_above"] if sm.spec.expect_above else sm.dist["pct_below"]) if sm.dist else None
            for sm in res.secondary_mechs
        }
        strad_rate = sec_rates.get("realized_to_straddle_implied")
        crush_rate = sec_rates.get("iv_change")
        for ir in res.instruments:
            p = ir.payoff_clean
            inf = ir.inference_clean
            be_hs = ir.cost_stress["breakeven_half_spread_pct"] if ir.cost_stress else None
            r1 = _rung_by_label(ir.cost_stress, "comm_0.65_hs_1pct")
            pp = ir.payoff_pure_print
            ev_fired = (
                (res.primary_mech.dist["pct_above"] if ir.expect_above else res.primary_mech.dist["pct_below"])
                if res.primary_mech.dist is not None
                else None
            )
            rows.append(
                {
                    "Universe": res.universe,
                    "H": res.spec.hid,
                    "Window": res.window,
                    "Vehicle": ir.vehicle_id,
                    "Mech Fired%": f"{ev_fired * 100.0:.1f}%" if ev_fired is not None else "n/a",
                    "Strad Fired%": f"{strad_rate * 100.0:.1f}%" if (res.spec.hid in ("H3", "H4") and strad_rate is not None) else "n/a",
                    "ΔIV<0%": f"{crush_rate * 100.0:.1f}%" if (res.spec.hid == "H3" and crush_rate is not None) else "n/a",
                    "Clean n": ir.clean_n,
                    "Win%": _pct_s(p["win_rate"], signed=False, digits=1),
                    "PayoffR": _num_s(p["payoff_ratio"]),
                    "Mean%": _pct_s(p["mean"], signed=True),
                    "t(cl)": _num_s(inf["date_clustered_t_stat"]),
                    "BE hs%": _pct_s(be_hs, signed=True),
                    "+1%hs%": _pct_s(r1["mean_return"] if (r1 is not None and r1["mean_return"] is not None) else None, signed=True),
                    "PP Mean%": _pct_s(pp["mean"] if pp else None, signed=True),
                    "Verdict": ir.verdict,
                }
            )
    return pd.DataFrame(rows)


def _index_instruments(results: list[HypothesisWindowResult]) -> dict[tuple[str, str, str], InstrumentResult]:
    idx: dict[tuple[str, str, str], InstrumentResult] = {}
    for res in results:
        for ir in res.instruments:
            idx[(ir.hid, ir.window, ir.vehicle_id)] = ir
    return idx


def format_universe_comparison_table(
    unfiltered_results: list[HypothesisWindowResult],
    largecap_results: list[HypothesisWindowResult],
    include_verdict: bool = False,
) -> pd.DataFrame:
    """Side-by-side numeric comparison of Unfiltered FY2025 vs. $10B+ Large-Cap FY2025."""
    uf_map = _index_instruments(unfiltered_results)
    lc_map = _index_instruments(largecap_results)
    keys = sorted(set(uf_map) | set(lc_map))
    rows: list[dict[str, Any]] = []
    for k in keys:
        hid, win, vid = k
        u = uf_map.get(k)
        l = lc_map.get(k)

        def _extract(ir: InstrumentResult | None, prefix: str) -> dict[str, Any]:
            if ir is None:
                return {
                    f"{prefix} n": 0,
                    f"{prefix} PP%": "n/a",
                    f"{prefix} Win%": "n/a",
                    f"{prefix} PayoffR": "n/a",
                    f"{prefix} Mean%": "n/a",
                    f"{prefix} BE hs%": "n/a",
                    f"{prefix} PP Mean%": "n/a",
                }
            p = ir.payoff_clean
            pp_share = 100.0 * ir.pure_print_n / ir.clean_n if ir.clean_n else 0.0
            be = ir.cost_stress["breakeven_half_spread_pct"] if ir.cost_stress else None
            pp_m = ir.payoff_pure_print["mean"] if ir.payoff_pure_print else None
            return {
                f"{prefix} n": ir.clean_n,
                f"{prefix} PP%": f"{pp_share:.1f}%",
                f"{prefix} Win%": _pct_s(p["win_rate"], signed=False, digits=1),
                f"{prefix} PayoffR": _num_s(p["payoff_ratio"]),
                f"{prefix} Mean%": _pct_s(p["mean"], signed=True),
                f"{prefix} BE hs%": _pct_s(be, signed=True),
                f"{prefix} PP Mean%": _pct_s(pp_m, signed=True),
            }

        row: dict[str, Any] = {"H": hid, "Window": win, "Vehicle": vid}
        row.update(_extract(u, "All"))
        row.update(_extract(l, "$10B+"))
        if include_verdict:
            row["Verdict ($10B+)"] = l.verdict if l else "n/a"
        rows.append(row)
    return pd.DataFrame(rows)


# ---------------------------------------------------------------------------
# Visualizations (non-overlapping, publication-clean matplotlib figures)
# ---------------------------------------------------------------------------


def _safe_fin(v: float | None, scale: float = 1.0) -> float:
    return float(v * scale) if (v is not None and math.isfinite(v)) else np.nan


def plot_hypothesis_card(
    res: HypothesisWindowResult,
    save_path: Path | None = None,
) -> plt.Figure:
    """3-panel Hypothesis Card: (A) Mechanism histogram, (B) Win/Loss payoff, (C) Conditional & cost."""
    fig, axes = plt.subplots(1, 3, figsize=(16.5, 5.4), gridspec_kw={"width_ratios": [1.05, 1.15, 1.15]})
    ax_m, ax_p, ax_c = axes

    # Panel A: Event-deduplicated mechanism distribution
    mr = res.primary_mech
    ms = mr.spec
    d = mr.dist
    if d is None or mr.raw_values.size == 0:
        ax_m.text(0.5, 0.5, "No finite mechanism data", ha="center", va="center", transform=ax_m.transAxes, color="#475569")
        ax_m.set_title(f"A. Mechanism: {ms.label}")
    else:
        vals = mr.raw_values * ms.display_scale
        th_disp = ms.threshold * ms.display_scale
        q = d["quantiles"]
        lo = float(q["p1"] * ms.display_scale)
        hi = float(q["p99"] * ms.display_scale)
        if not (math.isfinite(lo) and math.isfinite(hi) and hi > lo):
            lo, hi = float(np.nanmin(vals)), float(np.nanmax(vals))
        if not (math.isfinite(lo) and math.isfinite(hi)):
            lo, hi = th_disp - 1.0, th_disp + 1.0
        elif hi <= lo:
            pad = max(abs(lo) * 0.1, 1.0)
            lo, hi = lo - pad, hi + pad

        clipped = vals[(vals >= lo) & (vals <= hi)]
        n_clip = len(vals) - len(clipped)
        bins = np.linspace(lo, hi, 36)
        counts, edges = np.histogram(clipped, bins=bins)
        centers = 0.5 * (edges[:-1] + edges[1:])
        fired_bins = (centers > th_disp) if ms.expect_above else (centers < th_disp)
        colors = np.where(fired_bins, "#0f766e", "#b91c1c")
        ax_m.bar(centers, counts, width=(edges[1] - edges[0]) * 0.92, color=colors, alpha=0.80, edgecolor="white", linewidth=0.3)
        ax_m.axvline(th_disp, color="#111827", linestyle="--", linewidth=1.6, label=f"Threshold ({ms.fmt_val(ms.threshold, signed=False)})")
        ax_m.axvline(d["median"] * ms.display_scale, color="#2563eb", linestyle="-.", linewidth=1.4, label=f"Median ({ms.fmt_val(d['median'])})")

        fired_rate = d["pct_above"] if ms.expect_above else d["pct_below"]
        info = (
            f"Events: {d['n']:,} (dedup)\n"
            f"Fired: {fired_rate * 100.0:.1f}%\n"
            f"Mean: {ms.fmt_val(d['mean'])}\n"
            f"Mean>th: {ms.fmt_val(d['mean_above'])}\n"
            f"Mean<th: {ms.fmt_val(d['mean_below'])}"
        )
        if n_clip > 0:
            info += f"\n({n_clip} outside p1–p99)"
        ax_m.text(
            0.97,
            0.97,
            info,
            transform=ax_m.transAxes,
            ha="right",
            va="top",
            fontsize=8.0,
            bbox={"boxstyle": "round,pad=0.35", "facecolor": "#f8fafc", "edgecolor": "#cbd5e1", "alpha": 0.92},
        )
        ax_m.set_title(f"A. Mechanism: {ms.label}")
        ax_m.set_xlabel(f"{ms.label} ({ms.unit_suffix.strip() or 'ratio'})")
        ax_m.set_ylabel("Unique Earnings Events")
        ax_m.legend(loc="upper left", fontsize=7.6, frameon=True)

    # Panel B: Instrument win/loss profile (None -> NaN with "n/a" labels, never 0.0)
    irs = res.instruments
    if not irs:
        ax_p.text(0.5, 0.5, "No clean instrument rows", ha="center", va="center", transform=ax_p.transAxes, color="#475569")
        ax_c.text(0.5, 0.5, "No clean instrument rows", ha="center", va="center", transform=ax_c.transAxes, color="#475569")
    else:
        labels = [ir.vehicle_id for ir in irs]
        y = np.arange(len(labels))
        bar_h = 0.34
        mean_wins = [_safe_fin(ir.payoff_clean["mean_win"], 100.0) for ir in irs]
        mean_losses = [_safe_fin(ir.payoff_clean["mean_loss"], 100.0) for ir in irs]

        ax_p.barh(y + bar_h / 2, [0.0 if np.isnan(v) else v for v in mean_wins], height=bar_h, color="#0f766e", alpha=0.88, label="Mean Win (%)")
        ax_p.barh(y - bar_h / 2, [0.0 if np.isnan(v) else v for v in mean_losses], height=bar_h, color="#b91c1c", alpha=0.85, label="Mean Loss (%)")
        ax_p.axvline(0.0, color="#111827", linewidth=1.0)
        finite_vals = [abs(v) for v in mean_wins + mean_losses if np.isfinite(v)]
        max_abs = max(finite_vals + [5.0])
        ax_p.set_xlim(-max_abs * 1.45, max_abs * 1.55)
        for i, ir in enumerate(irs):
            p = ir.payoff_clean
            pr = p["payoff_ratio"]
            pr_txt = f"{pr:.2f}" if (pr is not None and math.isfinite(pr)) else "n/a"
            mw_txt = f"{mean_wins[i]:+.1f}%" if np.isfinite(mean_wins[i]) else "n/a"
            ml_txt = f"{mean_losses[i]:+.1f}%" if np.isfinite(mean_losses[i]) else "n/a"
            x_w = (mean_wins[i] if np.isfinite(mean_wins[i]) else 0.0) + max_abs * 0.03
            x_l = (mean_losses[i] if np.isfinite(mean_losses[i]) else 0.0) - max_abs * 0.03
            ax_p.text(x_w, y[i] + bar_h / 2, f"{mw_txt} (W={p['win_rate'] * 100:.0f}%, PR={pr_txt})", va="center", ha="left", fontsize=7.3, color="#065f46")
            ax_p.text(x_l, y[i] - bar_h / 2, ml_txt, va="center", ha="right", fontsize=7.3, color="#7f1d1d")
        ax_p.set_yticks(y)
        ax_p.set_yticklabels(labels, fontsize=8.3)
        ax_p.invert_yaxis()
        ax_p.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax_p.set_xlabel("Return on Min Capital ($C_{min}$, %)")
        ax_p.set_title("B. Payoff Split: Mean Win vs. Mean Loss")
        ax_p.legend(loc="upper center", bbox_to_anchor=(0.5, -0.17), ncol=2, fontsize=7.6, frameon=True)

        # Panel C: Conditional return (Fired vs Failed) + Pure-Print + +1%hs
        fired_rets = [
            _safe_fin(ir.eval_cond["payoff_when_fired"]["mean"], 100.0)
            if (ir.eval_cond and ir.eval_cond["payoff_when_fired"])
            else np.nan
            for ir in irs
        ]
        failed_rets = [
            _safe_fin(ir.eval_cond["payoff_when_failed"]["mean"], 100.0)
            if (ir.eval_cond and ir.eval_cond["payoff_when_failed"])
            else np.nan
            for ir in irs
        ]
        hs1_rets: list[float] = []
        for ir in irs:
            r1 = _rung_by_label(ir.cost_stress, "comm_0.65_hs_1pct")
            hs1_rets.append(_safe_fin(r1["mean_return"], 100.0) if (r1 is not None and r1["mean_return"] is not None) else np.nan)
        pp_rets = [
            _safe_fin(ir.payoff_pure_print["mean"], 100.0) if ir.payoff_pure_print else np.nan
            for ir in irs
        ]
        bh = 0.19
        ax_c.barh(y - 1.5 * bh, fired_rets, height=bh, color="#0284c7", alpha=0.90, label="Ret | Mech Fired")
        ax_c.barh(y - 0.5 * bh, failed_rets, height=bh, color="#94a3b8", alpha=0.90, label="Ret | Mech Failed")
        ax_c.barh(y + 0.5 * bh, pp_rets, height=bh, color="#7c3aed", alpha=0.88, label="Pure-Print Mean")
        ax_c.barh(y + 1.5 * bh, hs1_rets, height=bh, color="#ea580c", alpha=0.88, label="+1% Half-Spread")
        ax_c.axvline(0.0, color="#111827", linewidth=1.0)
        ax_c.set_yticks(y)
        ax_c.set_yticklabels(labels, fontsize=8.3)
        ax_c.invert_yaxis()
        ax_c.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax_c.set_xlabel("Mean Return on Min Capital ($C_{min}$, %)")
        ax_c.set_title("C. Mechanism→Payoff, Pure-Print & Cost Stress")
        ax_c.legend(loc="upper center", bbox_to_anchor=(0.5, -0.17), ncol=2, fontsize=7.3, frameon=True)

    fig.suptitle(
        f"{res.spec.hid} [{res.window.upper()} | {res.universe}] — {res.spec.title}\n"
        f"\"{res.spec.plain_english}\"",
        fontsize=11.5,
        fontweight="bold",
        y=1.02,
    )
    fig.tight_layout()
    if save_path is not None:
        save_path.parent.mkdir(parents=True, exist_ok=True)
        fig.savefig(save_path, bbox_inches="tight", dpi=150)
    return fig



def plot_universe_comparison(
    unfiltered_results: list[HypothesisWindowResult],
    largecap_results: list[HypothesisWindowResult],
    save_path: Path | None = None,
) -> plt.Figure:
    """2×2 dashboard comparing Unfiltered FY2025 vs. $10B+ Large-Cap FY2025."""
    uf_map = _index_instruments(unfiltered_results)
    lc_map = _index_instruments(largecap_results)
    seen: dict[tuple[str, str], tuple[InstrumentResult | None, InstrumentResult | None]] = {}
    for (hid, win, vid) in sorted(set(uf_map) | set(lc_map)):
        k2 = (win, vid)
        if k2 not in seen:
            seen[k2] = (uf_map.get((hid, win, vid)), lc_map.get((hid, win, vid)))

    keys = sorted(seen.keys())
    if not keys:
        fig, ax = plt.subplots(figsize=(8.0, 4.0))
        ax.text(0.5, 0.5, "No instruments to compare", ha="center", va="center", transform=ax.transAxes)
        ax.set_xticks([])
        ax.set_yticks([])
        if save_path is not None:
            save_path.parent.mkdir(parents=True, exist_ok=True)
            fig.savefig(save_path, bbox_inches="tight", dpi=150)
        return fig

    labels = [f"{w}:{v}" for w, v in keys]
    x = np.arange(len(labels))
    w_bar = 0.38

    def _vals(fn) -> tuple[list[float], list[float]]:
        u_vals, l_vals = [], []
        for k in keys:
            u, l = seen[k]
            u_vals.append(fn(u) if u is not None else np.nan)
            l_vals.append(fn(l) if l is not None else np.nan)
        return u_vals, l_vals

    fig, axes = plt.subplots(2, 2, figsize=(16.5, 9.2), sharex=True)
    panels = [
        (axes[0, 0], "Mean Unit Return on $C_{min}$ (%)", lambda ir: _safe_fin(ir.payoff_clean["mean"], 100.0), 0.0),
        (axes[0, 1], "Breakeven Half-Spread (%)", lambda ir: _safe_fin(ir.cost_stress["breakeven_half_spread_pct"], 100.0) if ir.cost_stress else np.nan, 1.0),
        (axes[1, 0], "Pure-Print Trade Share (%)", lambda ir: (100.0 * ir.pure_print_n / ir.clean_n) if ir.clean_n else np.nan, None),
        (axes[1, 1], "Payoff Ratio (Mean Win / |Mean Loss|)", lambda ir: _safe_fin(ir.payoff_clean["payoff_ratio"], 1.0), 1.0),
    ]
    for ax, title, fn, ref_line in panels:
        uv, lv = _vals(fn)
        ax.bar(x - w_bar / 2, uv, width=w_bar, color="#64748b", alpha=0.88, label="Unfiltered FY2025")
        ax.bar(x + w_bar / 2, lv, width=w_bar, color="#0f766e", alpha=0.88, label="$10B+ Large-Cap FY2025")
        if ref_line is not None:
            ax.axhline(ref_line, color="#dc2626" if ref_line == 1.0 and "Spread" in title else "#111827", linestyle="--", linewidth=1.1)
        ax.set_title(title)
        ax.legend(loc="best", fontsize=8.0, frameon=True)
        ax.set_xticks(x)
        ax.set_xticklabels(labels, rotation=52, ha="right", fontsize=7.6)

    fig.suptitle(
        "Unfiltered FY2025 vs. $10B+ Large-Cap FY2025 — Standalone Mechanism & Payoff Comparison",
        fontsize=13,
        fontweight="bold",
        y=1.01,
    )
    fig.tight_layout()
    if save_path is not None:
        save_path.parent.mkdir(parents=True, exist_ok=True)
        fig.savefig(save_path, bbox_inches="tight", dpi=150)
    return fig


# ---------------------------------------------------------------------------
# Interactive human-first research helpers (used by 01_h1..06_h6 scripts)
# ---------------------------------------------------------------------------

_BASE_DIR = Path(__file__).resolve().parent
_NON_INTERACTIVE_BACKENDS = {"agg", "cairo", "pdf", "pgf", "ps", "svg", "template"}


def configure_style() -> Any:
    """Configure crisp, publication-quality matplotlib defaults and return ``plt``."""
    plt.rcParams.update(
        {
            "figure.facecolor": "white",
            "axes.facecolor": "#fbfcfd",
            "axes.edgecolor": "#cbd5e1",
            "axes.linewidth": 0.9,
            "axes.grid": True,
            "grid.color": "#e2e8f0",
            "grid.linewidth": 0.65,
            "grid.linestyle": "--",
            "axes.spines.top": False,
            "axes.spines.right": False,
            "axes.titlesize": 11,
            "axes.titleweight": "bold",
            "axes.labelsize": 9.5,
            "xtick.labelsize": 8.5,
            "ytick.labelsize": 8.5,
            "legend.fontsize": 8.2,
            "legend.framealpha": 0.94,
            "legend.edgecolor": "#cbd5e1",
            "figure.dpi": 110,
            "savefig.dpi": 150,
            "font.family": "sans-serif",
        }
    )
    return plt


def display_df(df: pd.DataFrame) -> None:
    """Use rich IPython ``display`` in Jupyter/Zed notebooks; full clean print headlessly."""
    if df is None or df.empty:
        print("(empty table)")
        return
    try:
        ipy = get_ipython()  # type: ignore[name-defined]
    except NameError:
        ipy = None
    if ipy is not None and "ZMQInteractiveShell" in type(ipy).__name__:
        from IPython.display import display

        display(df)
    else:
        with pd.option_context("display.max_columns", 60, "display.width", 260, "display.max_colwidth", 48):
            print(df.to_string(index=False))


def output_dir() -> Path:
    """Resolve hypothesis_mechanism output directory (respects ``MECHANISM_RESULTS_DIR``)."""
    return Path(os.environ.get("MECHANISM_RESULTS_DIR", str(_BASE_DIR / "output"))).expanduser()


def figure_path(name: str) -> Path | None:
    """Return PNG path under ``output/figures/`` when ``SAVE_FIGURES`` is enabled (default on)."""
    if os.environ.get("SAVE_FIGURES", "1") == "0":
        return None
    return output_dir() / "figures" / f"{name}.png"


def show_fig(fig: plt.Figure, save_path: Path | str | None = None) -> None:
    """Save figure when requested, then show interactively or close cleanly on headless backends."""
    if save_path is not None:
        p = Path(save_path)
        p.parent.mkdir(parents=True, exist_ok=True)
        fig.savefig(p, bbox_inches="tight", dpi=150)
    if plt.get_backend().lower() in _NON_INTERACTIVE_BACKENDS:
        plt.close(fig)
    else:
        plt.show()


def get_hypothesis_spec(hid: str) -> HypothesisSpec:
    """Lookup a hypothesis spec by ID (e.g. ``'H1'``)."""
    for spec in HYPOTHESIS_CATALOG:
        if spec.hid == hid:
            return spec
    raise KeyError(f"Unknown hypothesis id: {hid!r}")


def format_flag_breakdown(raw_df: pd.DataFrame) -> pd.DataFrame:
    """Compact table of Stage-1 hygiene & pure-print flag counts on ``raw_df``."""
    cols = [
        ("flag_stage1_clean", "All Stage-1 clean checks pass"),
        ("flag_all_print", "All legs traded on real prints"),
        ("flag_cap_ge_50", "Min capital floor >= $50"),
        ("flag_no_static_arb", "No static-arbitrage violation"),
        ("flag_not_0dte", "Exit is not 0-DTE"),
        ("flag_valid_spot_timing", "Valid spot > 0 & ET timing"),
    ]
    n = len(raw_df)
    rows: list[dict[str, Any]] = []
    for col, note in cols:
        if col not in raw_df.columns:
            continue
        t = int(raw_df[col].sum())
        rows.append(
            {
                "flag": col,
                "true_n": t,
                "false_n": n - t,
                "pct_true": round(100.0 * t / n, 1) if n else 0.0,
                "meaning": note,
            }
        )
    return pd.DataFrame(rows)


def load_hypothesis_bundle(
    hid: str,
    window: str,
    universe: str = "unfiltered",
    vehicle: str | None = None,
    use_stage1_clean: bool = False,
) -> dict[str, Any]:
    """Load raw matrix (zero hidden drops) and compute Rust ``cs_rust`` statistics for one hypothesis."""
    spec = get_hypothesis_spec(hid)
    if window not in spec.windows:
        raise ValueError(f"{hid} does not support window={window!r}; expected one of {spec.windows}")
    stem = "pre_earnings" if window == "pre" else "cross_earnings"
    data_dir = output_dir() / universe
    mat_path = data_dir / f"{stem}_matrix.parquet"
    if not mat_path.exists():
        raise FileNotFoundError(f"Missing matrix parquet: {mat_path}")
    raw_df = load_raw_matrix(mat_path)
    drops = load_drop_counts(data_dir / f"{stem}_drops.json")
    events_df = build_events_table(raw_df)

    ret_col = "unit_ret_cap" if use_stage1_clean else "unit_ret_min_cap"
    active_df = raw_df[raw_df["flag_stage1_clean"]].copy() if use_stage1_clean else raw_df.copy()
    trial_n, sr_var, _ = compute_window_cross_trial_stats(raw_df, stage1_clean_only=use_stage1_clean)
    universe_label = "Unfiltered FY2025" if universe == "unfiltered" else universe
    scope_label = "Stage-1 clean" if use_stage1_clean else "All executed rows"

    result = evaluate_hypothesis_window(
        df=raw_df,
        spec=spec,
        window=window,
        universe=universe_label,
        drops_counts=drops,
        trial_count=trial_n,
        sr_variance=sr_var,
        stage1_clean_only=use_stage1_clean,
    )
    focus_vehicle = vehicle if vehicle is not None else spec.instruments[0].vehicle_id
    inst_result = next((ir for ir in result.instruments if ir.vehicle_id == focus_vehicle), None)
    if inst_result is None:
        valid = [ir.vehicle_id for ir in result.instruments]
        raise ValueError(f"Vehicle {focus_vehicle!r} not available for {hid} ({window}); valid: {valid}")
    veh_df = active_df[active_df["vehicle_id"] == focus_vehicle].copy()

    return {
        "spec": spec,
        "window": window,
        "universe": universe,
        "universe_label": universe_label,
        "use_stage1_clean": use_stage1_clean,
        "scope_label": scope_label,
        "ret_col": ret_col,
        "focus_vehicle": focus_vehicle,
        "raw_df": raw_df,
        "events_df": events_df,
        "active_df": active_df,
        "veh_df": veh_df,
        "result": result,
        "inst": inst_result,
        "trial_count": trial_n,
        "sr_variance": sr_var,
    }


def print_dataset_summary(bundle: dict[str, Any]) -> None:
    """Print a concise 5-line overview of the loaded matrix and active toggle."""
    raw_df = bundle["raw_df"]
    events_df = bundle["events_df"]
    veh_df = bundle["veh_df"]
    n_clean = int(raw_df["flag_stage1_clean"].sum())
    n_pp = int(raw_df["flag_all_print"].sum())
    n_fin_veh = int(pd.to_numeric(veh_df[bundle["ret_col"]], errors="coerce").notna().sum())
    has_attr = (
        100.0 * raw_df["has_daily_attr"].fillna(False).astype(bool).mean()
        if "has_daily_attr" in raw_df.columns
        else 0.0
    )
    print(f"Hypothesis  : {bundle['spec'].hid} — {bundle['spec'].title} | window={bundle['window']} | universe={bundle['universe']}")
    print(f"Raw matrix  : {len(raw_df):,} executed rows across {len(events_df):,} unique (symbol, earnings_date) events")
    print(f"Data quality: stage1_clean={n_clean:,} ({100.0 * n_clean / len(raw_df):.1f}%) | all_print={n_pp:,} ({100.0 * n_pp / len(raw_df):.1f}%) | daily_attr={has_attr:.1f}%")
    print(f"Active scope: USE_STAGE1_CLEAN={bundle['use_stage1_clean']} ({bundle['scope_label']}) -> focus vehicle '{bundle['focus_vehicle']}' n={n_fin_veh:,}")
    print(f"Date range  : {raw_df['earnings_date'].min()} -> {raw_df['earnings_date'].max()} (trials={bundle['trial_count']})")


def format_focus_pnl_table(bundle: dict[str, Any]) -> pd.DataFrame:
    """Compact win/loss & return distribution table (``%`` via ``cs_rust`` + ``$`` summary)."""
    ir: InstrumentResult = bundle["inst"]
    p = ir.payoff_clean
    inf = ir.inference_clean
    veh_df = bundle["veh_df"]
    pnl_s = pd.to_numeric(veh_df["option_pnl"], errors="coerce").to_numpy(dtype=float)
    pnl_ok = pnl_s[np.isfinite(pnl_s)]
    wins_usd = pnl_ok[pnl_ok > 0.0]
    losses_usd = pnl_ok[pnl_ok < 0.0]

    row = {
        "vehicle": ir.vehicle_id,
        "n": int(p["n"]),
        "win_n": int(p["win_n"]),
        "loss_n": int(p["loss_n"]),
        "win%": _pct_s(p["win_rate"], signed=False, digits=1),
        "loss%": _pct_s(p["loss_rate"], signed=False, digits=1),
        "mean_win%": _pct_s(p["mean_win"], signed=True),
        "mean_loss%": _pct_s(p["mean_loss"], signed=True),
        "median_win%": _pct_s(p["median_win"], signed=True),
        "median_loss%": _pct_s(p["median_loss"], signed=True),
        "payoff_ratio": _num_s(p["payoff_ratio"]),
        "gain_to_pain": _num_s(p["gain_to_pain"]),
        "mean%": _pct_s(p["mean"], signed=True),
        "median%": _pct_s(p["median"], signed=True),
        "skew": _num_s(p["skewness"]),
        "cvar95_loss%": _pct_s(p["cvar_95"], signed=False),
        "t(cl)": _num_s(inf["date_clustered_t_stat"]),
        "psr": _num_s(inf["psr_vs_zero"]),
        "dsr": _num_s(inf["dsr"]),
        "mean_win$": _usd_s(float(np.mean(wins_usd)) if wins_usd.size else None),
        "mean_loss$": _usd_s(float(np.mean(losses_usd)) if losses_usd.size else None),
        "mean$": _usd_s(float(np.mean(pnl_ok)) if pnl_ok.size else None),
    }
    return pd.DataFrame([row])


def format_focus_conditional_table(bundle: dict[str, Any]) -> pd.DataFrame:
    """Compact Fired-vs-Failed table for the focus vehicle (+ Greek attribution when available)."""
    res: HypothesisWindowResult = bundle["result"]
    ir: InstrumentResult = bundle["inst"]
    ec = ir.eval_cond
    rule_prefix = res.primary_mech.spec.fmt_val(res.primary_mech.spec.threshold, signed=False)
    rule_str = (">" if ir.expect_above else "<") + rule_prefix
    if ec is None:
        return pd.DataFrame([{"vehicle": ir.vehicle_id, "rule": rule_str, "fired_n": 0, "failed_n": 0, "miss_n": ir.mech_missing_n}])
    pf = ec["payoff_when_fired"]
    px = ec["payoff_when_failed"]
    rf = pf["mean"] if pf else None
    rx = px["mean"] if px else None
    diff_fx = (rf - rx) if (rf is not None and rx is not None and math.isfinite(rf) and math.isfinite(rx)) else None
    row: dict[str, Any] = {
        "vehicle": ir.vehicle_id,
        "rule": rule_str,
        "fired_n": int(ec["fired_n"]),
        "failed_n": int(ec["failed_n"]),
        "miss_n": int(ir.mech_missing_n),
        "fired%": _pct_s(ec["fired_rate"], signed=False, digits=1),
        "ret|fired": _pct_s(rf, signed=True),
        "win%|fired": _pct_s(pf["win_rate"] if pf else None, signed=False, digits=1),
        "ret|failed": _pct_s(rx, signed=True),
        "win%|failed": _pct_s(px["win_rate"] if px else None, signed=False, digits=1),
        "delta(F-X)": _pct_s(diff_fx, signed=True),
    }
    ga = ir.greeks_all
    if ga["has_daily_attr_pct"] is not None and ga["has_daily_attr_pct"] > 0.0:
        row["daily_attr%"] = f"{ga['has_daily_attr_pct']:.1f}%"
        row["delta$"] = _usd_s(ga["delta_pnl"])
        row["gamma$"] = _usd_s(ga["gamma_pnl"])
        row["theta$"] = _usd_s(ga["theta_pnl"])
        row["vega$"] = _usd_s(ga["vega_pnl"])
        row["unexp$"] = _usd_s(ga["unexplained_pnl"])
    return pd.DataFrame([row])


def format_hypothesis_comparison_table(res: HypothesisWindowResult) -> pd.DataFrame:
    """Compact pure-numeric comparison across all instruments for one hypothesis (no verdict labels)."""
    rows: list[dict[str, Any]] = []
    for ir in res.instruments:
        p = ir.payoff_clean
        inf = ir.inference_clean
        pp = ir.payoff_pure_print
        pp_inf = ir.inference_pure_print
        be_hs = ir.cost_stress["breakeven_half_spread_pct"] if ir.cost_stress else None
        r1 = _rung_by_label(ir.cost_stress, "comm_0.65_hs_1pct")
        r2 = _rung_by_label(ir.cost_stress, "comm_0.65_hs_2pct")
        rows.append(
            {
                "vehicle": ir.vehicle_id,
                "n": int(ir.clean_n),
                "win%": _pct_s(p["win_rate"], signed=False, digits=1),
                "mean_win%": _pct_s(p["mean_win"], signed=True),
                "mean_loss%": _pct_s(p["mean_loss"], signed=True),
                "payoff_ratio": _num_s(p["payoff_ratio"]),
                "mean%": _pct_s(p["mean"], signed=True),
                "median%": _pct_s(p["median"], signed=True),
                "t(cl)": _num_s(inf["date_clustered_t_stat"]),
                "dsr": _num_s(inf["dsr"]),
                "be_hs%": _pct_s(be_hs, signed=True),
                "+1%hs%": _pct_s(r1["mean_return"] if r1 else None, signed=True),
                "+2%hs%": _pct_s(r2["mean_return"] if r2 else None, signed=True),
                "pp_n": int(ir.pure_print_n),
                "pp_mean%": _pct_s(pp["mean"] if pp else None, signed=True),
                "pp_t(cl)": _num_s(pp_inf["date_clustered_t_stat"] if pp_inf else None),
            }
        )
    return pd.DataFrame(rows)


def extreme_trades_tables(bundle: dict[str, Any], n: int = 10) -> tuple[pd.DataFrame, pd.DataFrame]:
    """Return ``(best_n, worst_n)`` DataFrames for sanity-checking real trades."""
    cols = [
        "symbol",
        "earnings_date",
        "spot_entry",
        "spot_ret_pct",
        "iv_entry",
        "iv_exit",
        "iv_change",
        "min_capital_floor",
        "option_pnl",
        "unit_ret_min_cap",
        "all_print",
    ]
    veh_df = bundle["veh_df"]
    avail = [c for c in cols if c in veh_df.columns]
    sub = veh_df[avail].copy()
    sub = sub[np.isfinite(pd.to_numeric(sub[bundle["ret_col"]], errors="coerce").to_numpy(dtype=float))]
    sort_col = "unit_ret_min_cap"
    for c in ("spot_entry", "spot_ret_pct", "min_capital_floor", "option_pnl"):
        if c in sub.columns:
            sub[c] = pd.to_numeric(sub[c], errors="coerce").round(2)
    for c in ("iv_entry", "iv_exit", "iv_change"):
        if c in sub.columns:
            sub[c] = pd.to_numeric(sub[c], errors="coerce").round(4)
    if "unit_ret_min_cap" in sub.columns:
        sub["unit_ret_min_cap"] = (pd.to_numeric(sub["unit_ret_min_cap"], errors="coerce") * 100.0).round(2)
        sub = sub.rename(columns={"unit_ret_min_cap": "unit_ret_%"})
        sort_col = "unit_ret_%"
    best = sub.sort_values(sort_col, ascending=False).head(n).reset_index(drop=True)
    worst = sub.sort_values(sort_col, ascending=True).head(n).reset_index(drop=True)
    return best, worst


def _draw_mechanism_hist(ax: plt.Axes, mr: MechanismResult) -> None:
    ms = mr.spec
    d = mr.dist
    if d is None or mr.raw_values.size == 0:
        ax.text(0.5, 0.5, "No finite mechanism observations", ha="center", va="center", transform=ax.transAxes, color="#475569")
        ax.set_title(ms.label)
        return
    vals = mr.raw_values * ms.display_scale
    th_disp = ms.threshold * ms.display_scale
    q = d["quantiles"]
    lo = float(q["p1"] * ms.display_scale)
    hi = float(q["p99"] * ms.display_scale)
    if not (math.isfinite(lo) and math.isfinite(hi) and hi > lo):
        lo, hi = float(np.nanmin(vals)), float(np.nanmax(vals))
    if hi <= lo:
        pad = max(abs(lo) * 0.1, 1.0)
        lo, hi = lo - pad, hi + pad
    clipped = vals[(vals >= lo) & (vals <= hi)]
    n_clip = int(len(vals) - len(clipped))
    bins = np.linspace(lo, hi, 38)
    counts, edges = np.histogram(clipped, bins=bins)
    centers = 0.5 * (edges[:-1] + edges[1:])
    fired = (centers > th_disp) if ms.expect_above else (centers < th_disp)
    colors = np.where(fired, "#0f766e", "#b91c1c")
    ax.bar(centers, counts, width=(edges[1] - edges[0]) * 0.92, color=colors, alpha=0.82, edgecolor="white", linewidth=0.35)
    if counts.size:
        ax.set_ylim(0.0, float(counts.max()) * 1.28)
    ax.axvline(th_disp, color="#0f172a", linestyle="--", linewidth=1.6, label=f"Threshold {ms.fmt_val(ms.threshold, signed=False)}")
    ax.axvline(d["median"] * ms.display_scale, color="#0284c7", linestyle="-.", linewidth=1.5, label=f"Median {ms.fmt_val(d['median'])}")
    ax.axvline(d["mean"] * ms.display_scale, color="#d97706", linestyle=":", linewidth=1.7, label=f"Mean {ms.fmt_val(d['mean'])}")

    fired_rate = d["pct_above"] if ms.expect_above else d["pct_below"]
    clip_line = f"\nClipped p1-p99: {n_clip:,}" if n_clip > 0 else ""
    info = (
        f"Events: {int(d['n']):,} (dedup)\n"
        f"Fired: {fired_rate * 100.0:.1f}%\n"
        f"Mean > th: {ms.fmt_val(d['mean_above'])}\n"
        f"Mean < th: {ms.fmt_val(d['mean_below'])}"
        f"{clip_line}"
    )
    ax.text(
        0.97,
        0.96,
        info,
        transform=ax.transAxes,
        ha="right",
        va="top",
        fontsize=8.2,
        bbox={"boxstyle": "round,pad=0.38", "facecolor": "white", "edgecolor": "#cbd5e1", "alpha": 0.94},
    )
    ax.set_title(ms.label)
    ax.set_xlabel(f"{ms.label} ({ms.unit_suffix.strip() or 'ratio'})")
    ax.set_ylabel("Unique Earnings Events")
    ax.legend(loc="upper left", frameon=True)


def plot_mechanism_chart(
    bundle: dict[str, Any],
    show_secondary: bool = True,
    mech_cols: tuple[str, ...] | None = None,
    save_path: Path | None = None,
) -> plt.Figure:
    """Chart 1 — Event-deduplicated market mechanism histogram (1 or 2 crisp panels)."""
    res: HypothesisWindowResult = bundle["result"]
    all_mechs = [res.primary_mech] + list(res.secondary_mechs)
    if mech_cols is not None:
        by_col = {m.spec.column: m for m in all_mechs}
        mechs = [by_col[c] for c in mech_cols if c in by_col]
        if not mechs:
            mechs = [res.primary_mech]
    else:
        mechs = [res.primary_mech]
        if show_secondary and res.secondary_mechs:
            mechs.append(res.secondary_mechs[0])
    ncols = len(mechs)
    fig, axes = plt.subplots(1, ncols, figsize=(6.8 * ncols + 0.8, 4.6), squeeze=False)
    for ax, mr in zip(axes[0], mechs):
        _draw_mechanism_hist(ax, mr)
    fig.suptitle(
        f"{res.spec.hid} [{bundle['window'].upper()} | {bundle['universe']}] — Market Mechanism ({bundle['scope_label']})",
        fontsize=12,
        fontweight="bold",
        y=1.02,
    )
    fig.tight_layout()
    if save_path is not None:
        show_fig(fig, save_path)
    return fig


def _draw_pnl_hist(
    ax: plt.Axes,
    values: np.ndarray,
    is_dollars: bool,
    mean_val: float | None,
    median_val: float | None,
    mean_win: float | None,
    mean_loss: float | None,
    title: str,
    xlabel: str,
) -> None:
    fin = values[np.isfinite(values)]
    if fin.size == 0:
        ax.text(0.5, 0.5, "No finite P&L rows", ha="center", va="center", transform=ax.transAxes, color="#475569")
        ax.set_title(title)
        return
    lo, hi = np.quantile(fin, [0.01, 0.99])
    if not (math.isfinite(lo) and math.isfinite(hi) and hi > lo):
        lo, hi = float(np.min(fin)), float(np.max(fin))
    if hi <= lo:
        pad = max(abs(lo) * 0.1, 1.0)
        lo, hi = lo - pad, hi + pad
    clipped = fin[(fin >= lo) & (fin <= hi)]
    n_clip = int(fin.size - clipped.size)
    bins = np.linspace(lo, hi, 40)
    counts, edges = np.histogram(clipped, bins=bins)
    centers = 0.5 * (edges[:-1] + edges[1:])
    colors = np.where(centers >= 0.0, "#0f766e", "#b91c1c")
    ax.bar(centers, counts, width=(edges[1] - edges[0]) * 0.92, color=colors, alpha=0.80, edgecolor="white", linewidth=0.35)
    if counts.size:
        ax.set_ylim(0.0, float(counts.max()) * 1.26)
    ax.axvline(0.0, color="#0f172a", linewidth=1.2, alpha=0.85)

    def _fmt(v: float) -> str:
        return f"${v:+,.0f}" if is_dollars else f"{v:+.1f}%"

    for val, color, ls, lbl in [
        (mean_win, "#047857", "--", "Mean win"),
        (mean_loss, "#991b1b", "--", "Mean loss"),
        (mean_val, "#d97706", "-", "Overall mean"),
        (median_val, "#0284c7", "-.", "Median"),
    ]:
        if val is not None and math.isfinite(val):
            ax.axvline(val, color=color, linestyle=ls, linewidth=1.6, label=f"{lbl}: {_fmt(val)}")

    clip_note = f" (display clipped p1–p99; {n_clip:,} outliers outside)" if n_clip > 0 else ""
    ax.set_title(title)
    ax.set_xlabel(f"{xlabel}{clip_note}")
    ax.set_ylabel("Trades")
    if is_dollars:
        ax.xaxis.set_major_formatter(mtick.StrMethodFormatter("${x:,.0f}"))
    else:
        ax.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    ax.legend(loc="upper left", frameon=True, fontsize=8.0)


def plot_pnl_distribution_chart(
    bundle: dict[str, Any],
    save_path: Path | None = None,
) -> plt.Figure:
    """Chart 2 — Side-by-side Dollar P&L (``option_pnl``) and Unit Return (``%`` on C_min) histograms."""
    veh_df = bundle["veh_df"]
    ir: InstrumentResult = bundle["inst"]
    p = ir.payoff_clean

    usd = pd.to_numeric(veh_df["option_pnl"], errors="coerce").to_numpy(dtype=float)
    usd_fin = usd[np.isfinite(usd)]
    usd_wins = usd_fin[usd_fin > 0.0]
    usd_losses = usd_fin[usd_fin < 0.0]

    ret_pct = pd.to_numeric(veh_df[bundle["ret_col"]], errors="coerce").to_numpy(dtype=float) * 100.0

    fig, (ax_usd, ax_ret) = plt.subplots(1, 2, figsize=(13.6, 4.9))
    _draw_pnl_hist(
        ax_usd,
        usd,
        is_dollars=True,
        mean_val=float(np.mean(usd_fin)) if usd_fin.size else None,
        median_val=float(np.median(usd_fin)) if usd_fin.size else None,
        mean_win=float(np.mean(usd_wins)) if usd_wins.size else None,
        mean_loss=float(np.mean(usd_losses)) if usd_losses.size else None,
        title=f"Dollar P&L per 1-Contract Trade (n={len(usd_fin):,})",
        xlabel="option_pnl ($)",
    )
    _draw_pnl_hist(
        ax_ret,
        ret_pct,
        is_dollars=False,
        mean_val=_safe_fin(p["mean"], 100.0),
        median_val=_safe_fin(p["median"], 100.0),
        mean_win=_safe_fin(p["mean_win"], 100.0),
        mean_loss=_safe_fin(p["mean_loss"], 100.0),
        title=f"Unit Return on Min Capital (W={p['win_rate'] * 100:.1f}%, PR={_num_s(p['payoff_ratio'])})",
        xlabel="Return on C_min (%)",
    )
    fig.suptitle(
        f"{bundle['spec'].hid} [{bundle['window'].upper()} | {bundle['universe']}] — "
        f"{ir.vehicle_id} Per-Trade P&L Distribution ({bundle['scope_label']})",
        fontsize=12,
        fontweight="bold",
        y=1.02,
    )
    fig.tight_layout()
    if save_path is not None:
        show_fig(fig, save_path)
    return fig


def plot_mechanism_scatter_and_cond_chart(
    bundle: dict[str, Any],
    save_path: Path | None = None,
) -> plt.Figure:
    """Chart 3 — Mechanism-vs-Return scatter (colored by ``all_print``) + Fired vs. Failed bar chart."""
    res: HypothesisWindowResult = bundle["result"]
    ir: InstrumentResult = bundle["inst"]
    ms = res.primary_mech.spec
    veh_df = bundle["veh_df"]
    ref_tbl = res.primary_mech.ref_table

    fig, (ax_sc, ax_bar) = plt.subplots(1, 2, figsize=(13.6, 5.0), gridspec_kw={"width_ratios": [1.35, 1.0]})

    # Left: Scatter of deduplicated mechanism value vs unit return %
    if not ref_tbl.empty and not veh_df.empty:
        joined = veh_df.merge(ref_tbl, on=["symbol", "earnings_date"], how="left")
        x = pd.to_numeric(joined["_mech_ref_val"], errors="coerce").to_numpy(dtype=float) * ms.display_scale
        y = pd.to_numeric(joined[bundle["ret_col"]], errors="coerce").to_numpy(dtype=float) * 100.0
        ap = joined["all_print"].fillna(False).astype(bool).to_numpy(dtype=bool)
        ok = np.isfinite(x) & np.isfinite(y)
        x, y, ap = x[ok], y[ok], ap[ok]
        if x.size:
            x_lo, x_hi = np.quantile(x, [0.01, 0.99])
            y_lo, y_hi = np.quantile(y, [0.01, 0.99])
            in_box = (x >= x_lo) & (x <= x_hi) & (y >= y_lo) & (y <= y_hi)
            n_clip = int(x.size - int(np.sum(in_box)))
            x_p, y_p, ap_p = x[in_box], y[in_box], ap[in_box]
            ax_sc.scatter(x_p[~ap_p], y_p[~ap_p], s=18, alpha=0.45, color="#64748b", edgecolors="none", label=f"Surface/parity marks (n={int(np.sum(~ap)):,})")
            ax_sc.scatter(x_p[ap_p], y_p[ap_p], s=22, alpha=0.72, color="#0f766e", edgecolors="none", label=f"Pure prints (n={int(np.sum(ap)):,})")
            ax_sc.axvline(ms.threshold * ms.display_scale, color="#0f172a", linestyle="--", linewidth=1.4, label=f"Threshold {ms.fmt_val(ms.threshold, signed=False)}")
            ax_sc.axhline(0.0, color="#b91c1c", linestyle=":", linewidth=1.2)
            clip_txt = f" (p1–p99 view; {n_clip:,} outliers)" if n_clip > 0 else ""
            ax_sc.set_title(f"Mechanism vs. Unit Return{clip_txt}")
            ax_sc.set_xlabel(f"{ms.label} ({ms.unit_suffix.strip() or 'ratio'})")
            ax_sc.set_ylabel("Unit Return on C_min (%)")
            ax_sc.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
            ax_sc.legend(loc="best", frameon=True, fontsize=8.0)
        else:
            ax_sc.text(0.5, 0.5, "No finite matched observations", ha="center", va="center", transform=ax_sc.transAxes)
    else:
        ax_sc.text(0.5, 0.5, "No mechanism reference series", ha="center", va="center", transform=ax_sc.transAxes)

    # Right: Conditional mean return (Fired vs. Failed) + optional Greek attribution summary
    ec = ir.eval_cond
    if ec is not None:
        pf = ec["payoff_when_fired"]
        px = ec["payoff_when_failed"]
        rf = _safe_fin(pf["mean"], 100.0) if pf else np.nan
        rx = _safe_fin(px["mean"], 100.0) if px else np.nan
        vals = [0.0 if np.isnan(rf) else rf, 0.0 if np.isnan(rx) else rx]
        lbls = [
            f"Fired\n(n={int(ec['fired_n']):,}, W={pf['win_rate'] * 100:.0f}%)" if pf else "Fired\n(n=0)",
            f"Failed\n(n={int(ec['failed_n']):,}, W={px['win_rate'] * 100:.0f}%)" if px else "Failed\n(n=0)",
        ]
        bars = ax_bar.bar([0, 1], vals, width=0.52, color=["#0f766e", "#b91c1c"], alpha=0.84, edgecolor="white")
        ax_bar.axhline(0.0, color="#0f172a", linewidth=1.1)
        span = max(max(abs(v) for v in vals), 2.0)
        ax_bar.set_ylim(min(min(vals), 0.0) - span * 0.35, max(max(vals), 0.0) + span * 0.35)
        for bar, v in zip(bars, [rf, rx]):
            if np.isfinite(v):
                va = "bottom" if v >= 0 else "top"
                off = span * 0.04 if v >= 0 else -span * 0.04
                ax_bar.text(bar.get_x() + bar.get_width() / 2, v + off, f"{v:+.2f}%", ha="center", va=va, fontweight="bold", fontsize=9.2)
        ax_bar.set_xticks([0, 1])
        ax_bar.set_xticklabels(lbls)
        ax_bar.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=1))
        ax_bar.set_ylabel("Mean Unit Return on C_min (%)")
        rule_txt = (">" if ir.expect_above else "<") + ms.fmt_val(ms.threshold, signed=False)
        ax_bar.set_title(f"Conditional Mean Return (rule: {rule_txt})")

        ga = ir.greeks_all
        if ga["has_daily_attr_pct"] is not None and ga["has_daily_attr_pct"] > 0.0:
            greek_note = (
                f"Mean Greek P&L ({ga['has_daily_attr_pct']:.0f}% covered):  "
                f"Δ {_usd_s(ga['delta_pnl'])} | Γ {_usd_s(ga['gamma_pnl'])} | "
                f"Θ {_usd_s(ga['theta_pnl'])} | V {_usd_s(ga['vega_pnl'])}"
            )
            ax_bar.text(
                0.5,
                0.03,
                greek_note,
                transform=ax_bar.transAxes,
                ha="center",
                va="bottom",
                fontsize=7.6,
                bbox={"boxstyle": "round,pad=0.3", "facecolor": "#f8fafc", "edgecolor": "#cbd5e1", "alpha": 0.94},
            )
    else:
        ax_bar.text(0.5, 0.5, "No conditional evaluation", ha="center", va="center", transform=ax_bar.transAxes)

    fig.suptitle(
        f"{res.spec.hid} [{bundle['window'].upper()} | {bundle['universe']}] — "
        f"{ir.vehicle_id}: Does the Mechanism Drive P&L? ({bundle['scope_label']})",
        fontsize=12,
        fontweight="bold",
        y=1.02,
    )
    fig.tight_layout()
    if save_path is not None:
        show_fig(fig, save_path)
    return fig


def plot_cost_and_prints_chart(
    bundle: dict[str, Any],
    save_path: Path | None = None,
) -> plt.Figure:
    """Chart 4 — Cost-stress ladder across hypothesis vehicles + All vs. Pure-Print comparison."""
    res: HypothesisWindowResult = bundle["result"]
    irs = res.instruments
    if not irs:
        fig, ax = plt.subplots(figsize=(8, 3.5))
        ax.text(0.5, 0.5, "No instruments available", ha="center", va="center", transform=ax.transAxes)
        return fig

    y = np.arange(len(irs))
    labels_cost = []
    for ir in irs:
        be = ir.cost_stress["breakeven_half_spread_pct"] if ir.cost_stress else None
        labels_cost.append(f"{ir.vehicle_id}\n(BE {_pct_s(be, signed=True)})")
    labels_pp = [f"{ir.vehicle_id}\n(PP n={ir.pure_print_n:,}/{ir.clean_n:,})" for ir in irs]

    fig, (ax_cost, ax_pp) = plt.subplots(1, 2, figsize=(13.8, max(4.3, 0.95 * len(irs) + 1.9)))

    # Left: Cost-stress ladder (Gross, $0.65, +1% hs, +2% hs)
    rungs_meta = [
        ("gross", "Gross", "#0f766e"),
        ("comm_0.65", "$0.65 comm", "#0284c7"),
        ("comm_0.65_hs_1pct", "+1% half-spread", "#d97706"),
        ("comm_0.65_hs_2pct", "+2% half-spread", "#b91c1c"),
    ]
    bh = 0.19
    offsets = [-1.5 * bh, -0.5 * bh, 0.5 * bh, 1.5 * bh]
    for (r_key, r_lbl, color), off in zip(rungs_meta, offsets):
        vals = []
        for ir in irs:
            r = _rung_by_label(ir.cost_stress, r_key)
            vals.append(_safe_fin(r["mean_return"], 100.0) if (r and r["mean_return"] is not None) else np.nan)
        ax_cost.barh(y + off, vals, height=bh, color=color, alpha=0.86, label=r_lbl)
    ax_cost.axvline(0.0, color="#0f172a", linewidth=1.1)
    ax_cost.set_yticks(y)
    ax_cost.set_yticklabels(labels_cost)
    ax_cost.invert_yaxis()
    ax_cost.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    ax_cost.set_xlabel("Mean Unit Return on C_min (%)")
    ax_cost.set_title("Cost-Stress Ladder & Breakeven Half-Spread")
    ax_cost.legend(loc="upper center", bbox_to_anchor=(0.5, -0.17), ncol=2, frameon=True, fontsize=8.0)

    # Right: All trades (active scope) vs Pure-Print only
    all_means = [_safe_fin(ir.payoff_clean["mean"], 100.0) for ir in irs]
    pp_means = [_safe_fin(ir.payoff_pure_print["mean"], 100.0) if ir.payoff_pure_print else np.nan for ir in irs]
    bh2 = 0.34
    b1 = ax_pp.barh(y - bh2 / 2, all_means, height=bh2, color="#475569", alpha=0.86, label=f"All ({bundle['scope_label']})")
    b2 = ax_pp.barh(y + bh2 / 2, pp_means, height=bh2, color="#7c3aed", alpha=0.86, label="Pure-Print only (all_print=True)")
    ax_pp.axvline(0.0, color="#0f172a", linewidth=1.1)
    fin_vals = [abs(v) for v in all_means + pp_means if np.isfinite(v)]
    pad = max(fin_vals + [4.0]) * 0.04
    ax_pp.set_xlim(min([v for v in all_means + pp_means if np.isfinite(v)] + [0.0]) - pad * 7, max([v for v in all_means + pp_means if np.isfinite(v)] + [0.0]) + pad * 7)
    for bars in (b1, b2):
        for bar in bars:
            w = bar.get_width()
            if np.isfinite(w):
                ha = "left" if w >= 0 else "right"
                ax_pp.text(w + (pad if w >= 0 else -pad), bar.get_y() + bar.get_height() / 2, f"{w:+.2f}%", va="center", ha=ha, fontsize=7.8)
    ax_pp.set_yticks(y)
    ax_pp.set_yticklabels(labels_pp)
    ax_pp.invert_yaxis()
    ax_pp.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    ax_pp.set_xlabel("Mean Unit Return on C_min (%)")
    ax_pp.set_title("All Trades vs. Pure-Print Only")
    ax_pp.legend(loc="upper center", bbox_to_anchor=(0.5, -0.17), ncol=2, frameon=True, fontsize=8.0)

    fig.suptitle(
        f"{res.spec.hid} [{bundle['window'].upper()} | {bundle['universe']}] — "
        f"Instrument Comparison: Spread Sensitivity & Surface-Mark Check ({bundle['scope_label']})",
        fontsize=12,
        fontweight="bold",
        y=1.02,
    )
    fig.tight_layout()
    if save_path is not None:
        show_fig(fig, save_path)
    return fig
