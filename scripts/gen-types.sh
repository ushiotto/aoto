#!/bin/sh
# Rust の型から TypeScript の型を生成する。Command や Project、アプリと画面の間の型 (aoto-ipc) を変えたら実行する。
# CI は生成結果がコミット済みのものと一致するかを検査する。
set -eu
cd "$(dirname "$0")/.."
out="$PWD/apps/desktop/src/bindings"
rm -rf "$out"
TS_RS_EXPORT_DIR="$out" cargo test -q -p aoto-core --features ts export_bindings
TS_RS_EXPORT_DIR="$out" cargo test -q -p aoto-ipc --features ts export_bindings
