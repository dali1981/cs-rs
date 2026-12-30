"""Upload and execute the 2022-2025 butterfly study (pure mid primary) on QC Project 41523834.

Guarantees:
- Never modifies research.ipynb, qc_small_account_1k_study.py, or any existing local file.
- Uploads qc_butterfly_1k_study.py as a NEW file in QC project 41523834.
- Temporarily swaps main.py to a launcher inside try/finally and restores the exact canonical
  original main.py (qc_pre_earnings_grid.py: len=25004, sha256=5927ecf000d0c57c...).
- Waits for completed==True and status not starting with "In Progress" before reading logs.
- Saves aggregated plain-text JSON summary under research/quantconnect/notebooks/output/butterfly_1k/.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import sys
import time
import urllib.request
from pathlib import Path

PROJECT_ID = 41523834
STUDY_FILENAME = "qc_butterfly_1k_study.py"
REPO_ROOT = Path(__file__).resolve().parents[2]
STUDY_PATH = Path(__file__).resolve().parent / STUDY_FILENAME
CANON_MAIN_PATH = Path(__file__).resolve().parent / "qc_pre_earnings_grid.py"
EXPECTED_MAIN_LEN = 25004
EXPECTED_MAIN_SHA16 = "5927ecf000d0c57c"
OUT_DIR = Path(__file__).resolve().parent / "notebooks" / "output" / "butterfly_1k"
ENV_PATH = REPO_ROOT / ".env"


def load_env(path: Path) -> None:
    if not path.exists():
        return
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        os.environ.setdefault(k.strip(), v.strip().strip('"').strip("'"))


class QCClient:
    def __init__(self, user_id: str, api_token: str) -> None:
        self.user_id = user_id
        self.api_token = api_token

    def post(self, endpoint: str, payload: dict) -> dict:
        ts = str(int(time.time()))
        h = hashlib.sha256(f"{self.api_token}:{ts}".encode()).hexdigest()
        auth = base64.b64encode(f"{self.user_id}:{h}".encode()).decode()
        req = urllib.request.Request(
            f"https://www.quantconnect.com/api/v2/{endpoint}",
            data=json.dumps(payload).encode(),
            headers={"Authorization": f"Basic {auth}", "Timestamp": ts, "Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=60) as resp:
            return json.loads(resp.read().decode())

    def read_files(self, project_id: int) -> dict[str, str]:
        res = self.post("files/read", {"projectId": project_id})
        if not res.get("success"):
            raise RuntimeError(f"files/read failed: {res}")
        return {f["name"]: f["content"] for f in res.get("files", [])}

    def upsert_file(self, project_id: int, name: str, content: str, existing: set[str]) -> None:
        ep = "files/update" if name in existing else "files/create"
        res = self.post(ep, {"projectId": project_id, "name": name, "content": content})
        if not res.get("success"):
            raise RuntimeError(f"{ep}({name}) failed: {res}")
        existing.add(name)

    def compile_project(self, project_id: int) -> str:
        res = self.post("compile/create", {"projectId": project_id})
        if not res.get("success"):
            raise RuntimeError(f"compile/create failed: {res}")
        cid = res["compileId"]
        for _ in range(60):
            st = self.post("compile/read", {"projectId": project_id, "compileId": cid})
            if st.get("state") == "BuildSuccess":
                return cid
            if st.get("state") == "BuildError":
                raise RuntimeError(f"BuildError: {st.get('logs')}")
            time.sleep(2)
        raise TimeoutError(f"Compile {cid} timed out")

    def run_backtest(self, project_id: int, compile_id: str, name: str, timeout_s: int = 600) -> tuple[str, dict]:
        res = self.post("backtests/create", {"projectId": project_id, "compileId": compile_id, "backtestName": name})
        if not res.get("success"):
            raise RuntimeError(f"backtests/create failed: {res}")
        bt_id = res["backtest"]["backtestId"]
        print(f"  launched {name}: https://www.quantconnect.com/terminal/{project_id}#open/{bt_id}", flush=True)
        t0 = time.time()
        while time.time() - t0 < timeout_s:
            st = self.post("backtests/read", {"projectId": project_id, "backtestId": bt_id})
            bt = st.get("backtest", {})
            status = str(bt.get("status", ""))
            if bt.get("error") or (bt.get("completed") is True and not status.lower().startswith("in progress")):
                print(f"  completed {bt_id} in {time.time() - t0:.1f}s | status={status} err={bt.get('error')}", flush=True)
                return bt_id, bt
            time.sleep(5)
        raise TimeoutError(f"Backtest {bt_id} timed out after {timeout_s}s")

    def read_all_logs(self, project_id: int, backtest_id: str) -> list[str]:
        all_lines: list[str] = []
        start = 0
        while True:
            res = self.post(
                "backtests/read/log",
                {"projectId": project_id, "backtestId": backtest_id, "start": start, "end": start + 200, "query": ""},
            )
            if not res.get("success"):
                raise RuntimeError(f"backtests/read/log failed: {res}")
            chunk = res.get("logs", [])
            all_lines.extend(chunk)
            total = int(res.get("length", len(all_lines)))
            start += len(chunk)
            if not chunk or start >= total:
                break
        return all_lines


def make_shim(mode: str, study_year: int) -> str:
    return (
        "from AlgorithmImports import *  # noqa: F403\n"
        "import qc_butterfly_1k_study as _m\n"
        f'_m.MODE = "{mode}"\n'
        f"_m.STUDY_YEAR = {study_year}\n\n"
        "class ButterflyRunner(_m.ButterflyPreEarningsStudy):\n"
        "    pass\n"
    )


def _unflatten_dict(d: dict) -> dict:
    out: dict = {}
    for k, v in d.items():
        if v is None:
            continue
        if "." in k:
            head, tail = k.split(".", 1)
            out.setdefault(head, {})[tail] = v
        else:
            out[k] = v
    return out


def _unpack_tables(obj):
    if isinstance(obj, dict):
        t = obj.get("_t")
        if t == "list" and "c" in obj and "r" in obj:
            cols = obj["c"]
            return [_unflatten_dict(dict(zip(cols, row))) for row in obj["r"]]
        if t == "map" and "c" in obj and "r" in obj:
            cols = obj["c"]
            return {lbl: {k: v for k, v in zip(cols, row) if v is not None} for lbl, row in obj["r"].items()}
        return {k: _unpack_tables(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [_unpack_tables(x) for x in obj]
    return obj


def parse_summary_payload(lines: list[str]) -> dict:
    begin_idx = end_idx = expected_chunks = None
    chunks: dict[int, str] = {}
    for idx, line in enumerate(lines):
        if "SUMMARY_JSON_BEGIN" in line:
            begin_idx = idx
            parts = line.split("chunks=")
            if len(parts) > 1:
                expected_chunks = int(parts[1].strip().split()[0])
        elif "SUMMARY_JSON_CHUNK:" in line:
            tail = line.split("SUMMARY_JSON_CHUNK:", 1)[1]
            c_idx_s, c_body = tail.split(":", 1)
            chunks[int(c_idx_s)] = c_body
        elif "SUMMARY_JSON_END" in line:
            end_idx = idx
    if begin_idx is None or end_idx is None:
        raise RuntimeError(f"Missing SUMMARY_JSON_BEGIN/END (begin={begin_idx}, end={end_idx}, got={len(chunks)}, exp={expected_chunks})")
    if expected_chunks is not None and len(chunks) != expected_chunks:
        raise RuntimeError(f"Truncated SUMMARY_JSON chunks: got {len(chunks)} of {expected_chunks}")
    return _unpack_tables(json.loads("".join(chunks[i] for i in sorted(chunks))))


def main() -> int:
    load_env(ENV_PATH)
    uid, tok = os.environ.get("QC_USER_ID", ""), os.environ.get("QC_API_TOKEN", "")
    if not uid or not tok:
        raise SystemExit("QC_USER_ID / QC_API_TOKEN missing from .env or environment")

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    qc = QCClient(uid, tok)
    if not qc.post("authenticate", {}).get("success"):
        raise SystemExit("QC auth failed")

    orig_files = qc.read_files(PROJECT_ID)
    orig_main = CANON_MAIN_PATH.read_text(encoding="utf-8")
    orig_len, orig_sha = len(orig_main), hashlib.sha256(orig_main.encode("utf-8")).hexdigest()
    assert orig_len == EXPECTED_MAIN_LEN and orig_sha[:16] == EXPECTED_MAIN_SHA16
    print(f"Loaded canonical main.py: len={orig_len} sha256={orig_sha[:16]}...", flush=True)

    existing = set(orig_files)
    study_code = STUDY_PATH.read_text(encoding="utf-8")
    assert len(study_code) < 64000, f"{STUDY_FILENAME} exceeds 64,000 chars ({len(study_code)})"
    only_analyze = "--analyze-only" in sys.argv
    meta_path = OUT_DIR / "collect_bt_meta.json"
    backtest_meta: dict[str, dict] = json.loads(meta_path.read_text()) if (only_analyze and meta_path.exists()) else {}
    years = () if only_analyze else (2022, 2023, 2024, 2025)

    try:
        qc.upsert_file(PROJECT_ID, STUDY_FILENAME, study_code, existing)
        print(f"Uploaded {STUDY_FILENAME} ({len(study_code)} chars)", flush=True)

        for yr in years:
            print(f"\n=== COLLECT {yr} (BUTTERFLIES) ===", flush=True)
            qc.upsert_file(PROJECT_ID, "main.py", make_shim("collect", yr), existing)
            cid = qc.compile_project(PROJECT_ID)
            bt_id, bt = qc.run_backtest(PROJECT_ID, cid, f"Butterfly1k Collect FY{yr}", timeout_s=600)
            logs = qc.read_all_logs(PROJECT_ID, bt_id)
            (OUT_DIR / f"qc_collect_{yr}_log.txt").write_text("\n".join(logs), encoding="utf-8")
            for line in logs:
                if "BFLY_COL" in line or "ERR " in line or "Exception" in line:
                    print("  LOG:", line, flush=True)
            if bt.get("error"):
                raise RuntimeError(f"Collect {yr} error: {bt.get('error')}")
            backtest_meta[f"collect_{yr}"] = {
                "backtest_id": bt_id,
                "url": f"https://www.quantconnect.com/terminal/{PROJECT_ID}#open/{bt_id}",
                "status": bt.get("status"), "error": bt.get("error"),
            }
            meta_path.write_text(json.dumps(backtest_meta, indent=2), encoding="utf-8")

        print("\n=== ANALYZE 2022-2025 (BUTTERFLIES, PURE MID) ===", flush=True)
        qc.upsert_file(PROJECT_ID, "main.py", make_shim("analyze", 2025), existing)
        cid = qc.compile_project(PROJECT_ID)
        bt_id, bt = qc.run_backtest(PROJECT_ID, cid, "Butterfly1k Analyze 2022-2025 Mid", timeout_s=300)
        logs = qc.read_all_logs(PROJECT_ID, bt_id)
        (OUT_DIR / "qc_analyze_log.txt").write_text("\n".join(logs), encoding="utf-8")
        if bt.get("error"):
            raise RuntimeError(f"Analyze error: {bt.get('error')}")
        backtest_meta["analyze"] = {
            "backtest_id": bt_id,
            "url": f"https://www.quantconnect.com/terminal/{PROJECT_ID}#open/{bt_id}",
            "status": bt.get("status"), "error": bt.get("error"),
        }
        for line in logs:
            if "SUMMARY_JSON_CHUNK:" not in line:
                print("  LOG:", line, flush=True)

        summary = parse_summary_payload(logs)
        summary["backtests"] = backtest_meta
        out_path = OUT_DIR / "qc_summary_butterfly_2022_2025.json"
        out_path.write_text(json.dumps(summary, indent=2), encoding="utf-8")
        print(f"\nSaved summary -> {out_path} ({out_path.stat().st_size} bytes)", flush=True)
        return 0
    finally:
        print("\nRestoring original main.py...", flush=True)
        qc.upsert_file(PROJECT_ID, "main.py", orig_main, existing)
        time.sleep(2)
        vf = qc.read_files(PROJECT_ID)
        restored = vf.get("main.py", "")
        r_sha = hashlib.sha256(restored.encode("utf-8")).hexdigest()
        if len(restored) != orig_len or r_sha != orig_sha:
            raise RuntimeError(f"main.py restore mismatch! len {len(restored)} vs {orig_len}")
        print(f"Verified main.py restored verbatim: len={len(restored)} sha256={r_sha[:16]}...", flush=True)
        print("QC project files:", [(k, len(v)) for k, v in vf.items()], flush=True)


if __name__ == "__main__":
    raise SystemExit(main())
