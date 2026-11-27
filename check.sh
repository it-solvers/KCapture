#!/bin/sh
# 검증 명령을 차례로 실행한다. 하나라도 실패하면 멈춘다.
set -eu
cd "$(dirname "$0")"

run() {
    echo "== $*"
    "$@"
}

run cargo fmt --all -- --check
run cargo clippy --workspace --all-targets -- -D warnings
run cargo test --workspace
echo "== 모든 검사 통과"
