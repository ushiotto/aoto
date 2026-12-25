#!/bin/sh
# 画面の見た目や部品を意図して変えたときに実行し、差分をコミットする (画像の差分が PR に現れる)。
#
#   scripts/update-visual.sh            台本・機能地図を作り直す。Linux (CI と同じ Playwright コンテナ) なら基準の画像も
#   scripts/update-visual.sh --from-ci  基準の画像を、このブランチの最新の CI が撮ったものに置き換える
#
# 基準の画像 (apps/desktop/visual/baseline) は CI の環境で撮ったものだけをコミットする。文字の描き方が OS で違うため。
# macOS では: 1) これを実行して commit / push  2) CI の frontend が画像の違いで落ちる
#             3) `scripts/update-visual.sh --from-ci` を実行して、画像を見てから commit / push
set -eu
cd "$(dirname "$0")/.."
baseline=apps/desktop/visual/baseline

if [ "${1:-}" = "--from-ci" ]; then
  head=$(git rev-parse HEAD)
  run=$(gh run list --workflow CI --commit "$head" --limit 1 --json databaseId --jq '.[0].databaseId')
  if [ -z "$run" ]; then
    echo "error: いまの commit ($head) の CI がありません。push して、frontend ジョブが終わってから実行してください。" >&2
    exit 1
  fi
  fetched=$(mktemp -d)
  gh run download "$run" --name visual --dir "$fetched" || {
    echo "error: CI ($run) から画像を取れませんでした。frontend ジョブが終わるまで待ってください (gh run watch $run)。" >&2
    exit 1
  }
  rm -rf "$baseline"
  cp -R "$fetched/out" "$baseline"
  rm -rf "$fetched"
  git status --short "$baseline"
  echo "ok: 基準の画像を CI ($run) のものに置き換えました。画像を見て、意図どおりならコミットしてください。"
  exit 0
fi

AOTO_UPDATE_GUI_SCRIPTS=1 cargo test -q -p aoto-harness --test gui_scripts -- --exact gui_scripts_match_the_model
cargo test -q -p aoto-harness --test gui_scripts
AOTO_UPDATE_GUI_SCRIPTS=1 cargo test -q -p aoto-harness --test gui_dialogs -- --exact the_dialog_scripts_match_what_the_app_answers
# 音声の台本は、アプリ本体 (macOS でだけビルドできる) の音声の持ち主が作る。
if [ "$(uname)" = "Darwin" ]; then
  AOTO_UPDATE_GUI_SCRIPTS=1 cargo test -q -p aoto-desktop -- --exact audio_tests::the_audio_script_for_the_screenshots_matches_the_controller
else
  echo "注意: 音声の台本 (apps/desktop/visual/scripts/audio.ts) は、この OS では作り直しません (macOS で実行してください。CI の desktop が検査します)。"
fi
[ -d apps/desktop/node_modules ] || (cd apps/desktop && npm ci)
# 機能地図を先に作り直す。画面を撮る検査 (tour) は機能地図を読むので、同時に走らせると古い地図と突き合わせて落ちる。
(cd apps/desktop && npx playwright install chromium --only-shell && npm run visual:update -- --project=map && npm run visual:update)
git status --short apps/desktop/visual/scripts docs/feature-map.md "$baseline"
if [ "$(uname)" != "Linux" ]; then
  echo "注意: 台本と機能地図を作り直しました。基準の画像はこの OS では作りません (見るだけなら apps/desktop/visual/out/)。"
  echo "      commit / push して CI が画像を撮ったあと、scripts/update-visual.sh --from-ci で基準を置き換えてください。"
fi
