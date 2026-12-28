#!/bin/sh
# 変更後に通すもの全部。CI (.github/workflows/ci.yml) も同じこのスクリプトを呼ぶので、
# ここが通れば CI も通る。検査を足すときは、ここに足す (CI だけ・手元だけの検査を作らない)。
#
#   scripts/check.sh            全部 (PR を出す前に)
#   scripts/check.sh fmt clippy 名前を並べると、その検査だけ
#   scripts/check.sh test:2/3   テストを 3 組に分けた 2 組めだけ (CI が並べて動かす。cargo-nextest が要る)
#   scripts/check.sh fast [cargo nextest run の引数]
#                               手元で速く確かめる (最適化つき)。例: fast -p aoto-engine chain::
#                               おまけの道具で、上の検査の代わりにはならない (文書のテストは動かない)
#
# 検査の名前:
#   ci        CI の定義 (.github/workflows/ci.yml) と、その判定のスクリプト (scripts/ci-*)。衝突の印が残っていないか
#   fmt       cargo fmt --check
#   clippy    clippy (アプリ本体以外。Cargo.toml の [workspace.lints] と clippy.toml が中身)
#   test      Rust のテスト全部 (アプリ本体以外。性質テスト・層の検査・音の指紋・文書のテストを含む)。
#             cargo-nextest があれば使い (速い)、なければ cargo test。動くテストは同じ
#   types     Rust から生成した TypeScript の型が、コミット済みのものと一致するか
#   deny      cargo deny (ライセンス・脆弱性・禁止クレート)
#   frontend  フロントエンドの検査 (apps/desktop)
#   visual    画面のスクリーンショット・機能地図・デザインの決まり (apps/desktop/visual)。画像を比べるのは Linux だけ
#   desktop   アプリ本体 (aoto-desktop) の clippy とテスト。macOS でだけ動く
#   bench     性能の計測が動くこと (scripts/bench.sh --smoke。時間は検査しない)
# まとめ:
#   rust      fmt clippy test types
#   all       ci rust deny frontend visual desktop bench (既定)
set -eu
cd "$(dirname "$0")/.."

# アプリ本体は Tauri (macOS の WebView) に依存するので、Linux でも動く検査からは外す。
PORTABLE="--workspace --exclude aoto-desktop"

step() {
  printf '\n== %s ==\n' "$1"
}

need_node_modules() {
  [ -d apps/desktop/node_modules ] || (cd apps/desktop && npm ci)
}

need_nextest() {
  cargo nextest --version >/dev/null 2>&1 || {
    echo "error: $1 には cargo-nextest が要ります。cargo install --locked cargo-nextest (か brew install cargo-nextest) で入れてください。" >&2
    echo "       全部を動かすだけなら、なくても動きます: scripts/check.sh test" >&2
    exit 1
  }
}

# 最適化つきで cargo を呼ぶ。桁あふれの検査と debug_assert は効いたまま。置き場は、最適化なしのビルドと分ける。
optimised() {
  CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_TARGET_DIR=target/fast cargo "$@"
}

# 確保を見張るテスト (.config/nextest.toml の profile.watch)。最適化は使わない Box の確保を消し、違反が見えなくなる
# (#247 で測った) ので、どの動かし方でも最適化しない。変えると scripts/tests/ci_test.py が落ちる。
watching() {
  CARGO_PROFILE_DEV_OPT_LEVEL=0 cargo nextest run --profile watch --locked "$@"
}

run_fast() {
  need_nextest fast
  export NEXTEST_STATUS_LEVEL="${NEXTEST_STATUS_LEVEL:-fail}" # 通ったテストは並べない
  # shellcheck disable=SC2086
  case " $* " in
    *" -p"* | *" --package"* | *" --workspace "*) ;;
    *) set -- $PORTABLE "$@" ;;
  esac
  rest=0 watched=4
  optimised nextest run --profile fast --locked "$@" || rest=$?
  # 見張るテストが 1 つも選ばれていないと分かったときだけ、最適化なしのビルドを省く。
  if ! names=$(optimised nextest list --profile watch --locked "$@" 2>/dev/null) || [ -n "$names" ]; then
    watched=0
    watching "$@" || watched=$?
  fi
  # 4 は、選ばれたテストがなかったとき。もう片方で動いていれば、それでよい。
  if [ "$rest" = 4 ]; then rest=$watched; elif [ "$watched" = 4 ]; then watched=0; fi
  [ "$rest" = 0 ] || exit "$rest"
  [ "$watched" = 0 ] || exit "$watched"
}

# テストの 1 組。1 組めは確保を見張るテストと文書のテスト (最適化なし)、残りの組は、ほかの全部を分ける (最適化つき)。
# 途中で落ちても最後まで動かし、落ちたものをすべて見せる。
run_shard() {
  need_nextest "テストを組に分ける"
  index=${1%/*} count=${1#*/} status=0
  [ "$count" -ge 2 ] || { echo "error: 組の数は 2 以上にしてください (分けないなら scripts/check.sh test)" >&2; exit 2; }
  if [ "$index" = 1 ]; then
    # shellcheck disable=SC2086
    watching $PORTABLE || status=$?
    # nextest は文書のテスト (compile_fail など) を動かさない。
    # shellcheck disable=SC2086
    cargo test $PORTABLE --locked --no-fail-fast --doc || status=$?
    [ "$status" = 0 ] || exit "$status"
    python3 scripts/ci-tests.py record "$1" "target/test-shards/$index.json" target/nextest/watch/junit.xml --doc
  else
    # slice は、テストを 1 つずつ順に配る。バイナリの一覧を手で書かないので、テストが増えても古くならない。
    # shellcheck disable=SC2086
    optimised nextest run --profile fast $PORTABLE --locked --partition "slice:$((index - 1))/$((count - 1))"
    CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_TARGET_DIR=target/fast \
      python3 scripts/ci-tests.py record "$1" "target/test-shards/$index.json" target/nextest/fast/junit.xml
  fi
}

# Rust のテスト全部 (アプリ本体以外)。途中で落ちても最後まで動かし、落ちたものをすべて見せる。
run_tests() {
  if ! cargo nextest --version >/dev/null 2>&1; then
    echo "cargo-nextest がないので cargo test で動かします (同じテスト。入れると速くなる: cargo install --locked cargo-nextest)"
    # shellcheck disable=SC2086
    cargo test $PORTABLE --locked --no-fail-fast
    return
  fi
  status=0
  # shellcheck disable=SC2086
  cargo nextest run $PORTABLE --locked || status=$?
  # nextest は文書のテスト (compile_fail など) を動かさない。
  # shellcheck disable=SC2086
  cargo test $PORTABLE --locked --no-fail-fast --doc || status=$?
  [ "$status" = 0 ] || exit "$status"
}

run() {
  case "$1" in
    ci)
      step "ci"
      ./scripts/check-conflict-marks.sh
      python3 scripts/tests/ci_test.py
      ;;
    fmt)
      step "fmt"
      cargo fmt --all --check
      ;;
    clippy)
      step "clippy"
      # shellcheck disable=SC2086
      cargo clippy $PORTABLE --all-targets --locked -- -D warnings
      ;;
    test)
      step "test"
      run_tests
      ;;
    test:[1-9]*/[1-9]*)
      step "$1"
      run_shard "${1#test:}"
      ;;
    types)
      step "types"
      ./scripts/gen-types.sh
      if [ -n "$(git status --porcelain apps/desktop/src/bindings)" ]; then
        git status --porcelain apps/desktop/src/bindings
        git diff apps/desktop/src/bindings
        echo "error: 生成された型がコミット済みのものと違います。scripts/gen-types.sh の結果 (apps/desktop/src/bindings) をコミットしてください。" >&2
        exit 1
      fi
      # どの型も、ソケットを渡るか、画面だけのものとして載っている。
      cargo test -q --locked -p aoto-ipc --test window
      ;;
    deny)
      step "deny"
      command -v cargo-deny >/dev/null || {
        echo "error: cargo-deny がありません。cargo install --locked cargo-deny で入れてください。" >&2
        exit 1
      }
      cargo deny check
      ;;
    frontend)
      step "frontend"
      need_node_modules
      # package.json に check があればそれが入口。なければビルド (型検査つき) とテスト。
      if (cd apps/desktop && node -e 'process.exit(JSON.parse(require("fs").readFileSync("package.json", "utf8")).scripts.check ? 0 : 1)'); then
        (cd apps/desktop && npm run check)
      else
        (cd apps/desktop && npm run build && npm test)
      fi
      ;;
    visual)
      step "visual"
      need_node_modules
      # ブラウザは 1 度入れれば、2 度めからは何もしない。
      (cd apps/desktop && npx playwright install chromium --only-shell && npm run visual)
      echo "画像: apps/desktop/visual/out/ (窓の大きさごと)、レポート: apps/desktop/visual/report/index.html"
      if [ "$(uname)" != "Linux" ]; then
        echo "注意: この OS では画像を作っただけで、基準の画像 (apps/desktop/visual/baseline) とは比べていません。"
        echo "      文字の描き方が OS で違うので、比べるのは CI (Linux の Playwright コンテナ) だけです。"
        echo "      機能地図とデザインの決まり (角丸・フォント・色) は、ここでも検査しました。"
      fi
      ;;
    desktop)
      step "desktop"
      if [ "$(uname)" != "Darwin" ]; then
        echo "error: アプリ本体の検査は macOS でだけ動きます (CI では desktop ジョブ)。" >&2
        exit 1
      fi
      # Tauri はビルド時にフロントエンドの成果物 (apps/desktop/dist) を取り込む。
      need_node_modules
      (cd apps/desktop && npm run build)
      cargo clippy -p aoto-desktop --all-targets --locked -- -D warnings
      status=0
      cargo test -p aoto-desktop --locked --no-fail-fast || status=$?
      # 書き出した音のビットは OS と CPU ごとに記録してある。macOS の記録を確かめるのは、このジョブ
      # (Linux の記録は、test のジョブが確かめる)。
      cargo test -p aoto-harness --test migrated_audio --locked || status=$?
      [ "$status" = 0 ] || exit "$status"
      ;;
    bench)
      step "bench"
      ./scripts/bench.sh --smoke
      ;;
    rust)
      for name in fmt clippy test types; do run "$name"; done
      ;;
    all)
      for name in ci rust deny frontend visual desktop bench; do run "$name"; done
      ;;
    *)
      echo "error: 知らない検査です: $1 (使えるもの: ci fmt clippy test test:<番号>/<数> fast types deny frontend visual desktop bench rust all)" >&2
      exit 2
      ;;
  esac
}

if [ "${1-}" = fast ]; then
  shift
  run_fast "$@"
  exit
fi

[ $# -gt 0 ] || set -- all
for name in "$@"; do run "$name"; done
printf '\nok: %s\n' "$*"
