#!/usr/bin/env bash
# Public API purity check.
#
# Asserts that no public cs-domain item outside infrastructure/ exposes a
# polars type (polars*::…, DataFrame, LazyFrame, Series) in a signature, a
# public field, an enum variant or a type alias.
#
# The check parses items with syn (tools/api-purity), so multi-line
# signatures and public fields are covered. It builds standalone, without the
# workspace's sibling path dependencies.
#
# Usage: bash scripts/check_public_api.sh
# Exit code: 0 = clean, 1 = violations found, 2 = could not run.

set -euo pipefail
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

echo "=== Public API purity check (cs-domain) ==="
cargo run --quiet --manifest-path tools/api-purity/Cargo.toml -- cs-domain/src
