#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

cargo build --release
# macOS: 덮어쓰기(cp)하면 코드서명 캐시 문제로 SIGKILL 될 수 있어 먼저 삭제
rm -f "$ROOT/util"
cp target/release/util "$ROOT/util"
echo "copied: $ROOT/util"
