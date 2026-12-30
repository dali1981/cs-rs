#!/usr/bin/env bash
# Build cs-python (cs_rust PyO3 extension) in release mode and install it into a Python venv.
#
# Usage:
#   bash scripts/install_cs_rust.sh [PYTHON_BIN]
#
# Defaults to ${CS_RS_PYTHON:-$HOME/.local/share/venvs/cs-rs/bin/python}.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

PY="${1:-${CS_RS_PYTHON:-$HOME/.local/share/venvs/cs-rs/bin/python}}"
if [ ! -x "$PY" ]; then
  echo "ERROR: Python executable not found or not executable: $PY" >&2
  exit 1
fi

echo "Building cs-python against: $PY ($("$PY" --version))"
PYO3_PYTHON="$PY" cargo build --release -p cs-python

TARGET_DIR="${CARGO_TARGET_DIR:-target}"
SITE_PACKAGES="$("$PY" -c "import sysconfig; print(sysconfig.get_paths()['platlib'])")"
mkdir -p "$SITE_PACKAGES"

if [ -f "$TARGET_DIR/release/libcs_rust.dylib" ]; then
  SRC="$TARGET_DIR/release/libcs_rust.dylib"
elif [ -f "$TARGET_DIR/release/libcs_rust.so" ]; then
  SRC="$TARGET_DIR/release/libcs_rust.so"
else
  echo "ERROR: built cdylib not found in $TARGET_DIR/release/ (expected libcs_rust.dylib or libcs_rust.so)" >&2
  exit 1
fi

DEST="$SITE_PACKAGES/cs_rust.so"
TMP_DEST="$DEST.tmp.$$"
cp -f "$SRC" "$TMP_DEST"
mv -f "$TMP_DEST" "$DEST"
echo "Installed $SRC -> $DEST"

"$PY" -c "import cs_rust; print('Verified import cs_rust from', cs_rust.__file__)"
