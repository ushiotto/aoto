#!/bin/sh
# 画面が自分で答えている決まりの、答え合わせの表 (apps/desktop/src/test/rules/) を、いまのモデルの答えに作り直す。
# アプリの決まりを意図して変えたときに実行し、落ちた画面のテストに合わせて src/logic/ を直す。
set -eu
cd "$(dirname "$0")/.."
AOTO_UPDATE_WINDOW_RULES=1 cargo test -q -p aoto-harness --test window_rules -- --exact the_window_reads_the_answers_of_the_model
cargo test -q -p aoto-harness --test window_rules
git status --short apps/desktop/src/test/rules
