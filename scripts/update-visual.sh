#!/bin/sh
# 画面の見た目や部品を意図して変えたときに実行し、差分をコミットする (画像の差分が PR に現れる)。
#
#   scripts/update-visual.sh            台本・機能地図を作り直す。Linux (CI と同じ Playwright コンテナ) なら基準の画像も
#   scripts/update-visual.sh --take     push したブランチの画像を CI に撮らせる (.github/workflows/pictures.yml)。PR は要らない
#   scripts/update-visual.sh --from-ci  基準の画像を、いまの commit で撮ったもの (--take か、PR の CI) に置き換える
#
# 基準の画像 (apps/desktop/visual/baseline) は CI の環境で撮ったものだけをコミットする。文字の描き方が OS で違うため。
# macOS では、画像を先に、PR をあとに (PR の最初の CI から緑になる):
#   1) これを実行して commit / push   2) --take   3) 撮り終わったら --from-ci。画像を見てから commit / push して、PR を開く
set -eu
cd "$(dirname "$0")/.."
baseline=apps/desktop/visual/baseline

if [ "${1:-}" = "--take" ]; then
  branch=$(git symbolic-ref --short HEAD)
  pushed=$(git ls-remote origin "refs/heads/$branch" | cut -f1)
  if [ "$pushed" != "$(git rev-parse HEAD)" ]; then
    echo "error: $branch のいまの commit が push されていません。撮るのは push したものなので、先に push してください。" >&2
    exit 1
  fi
  gh workflow run pictures.yml --ref "$branch"
  # PR の CI は main と合わせた画面を撮る。main の画面の変更が入っていないと、ここで撮ったものと違うことがある。
  git fetch -q origin main
  git merge-base --is-ancestor FETCH_HEAD HEAD ||
    echo "注意: このブランチには、いまの main が入っていません。main で画面が変わっていれば、PR の CI の画像と違います。"
  echo "ok: 撮り始めました。終わったら scripts/update-visual.sh --from-ci (様子: gh run list --workflow pictures.yml --branch $branch)"
  exit 0
fi

if [ "${1:-}" = "--from-ci" ]; then
  head=$(git rev-parse HEAD)
  run="" pictures=$(gh run list --workflow pictures.yml --commit "$head" --limit 1 \
    --json databaseId,status,conclusion --jq '.[] | "\(.status)/\(.conclusion) \(.databaseId)"')
  case "$pictures" in
    "") ;;
    completed/success*) run=${pictures#* } ;;
    completed/*) echo "注意: 画像だけの実行 (${pictures#* }) は成功していません (${pictures% *})。PR の CI の画像を探します。" >&2 ;;
    *)
      echo "error: 画像を撮っている途中です。終わってから、もう一度実行してください (gh run watch ${pictures#* })。" >&2
      exit 1
      ;;
  esac
  [ -n "$run" ] || run=$(gh run list --workflow CI --commit "$head" --limit 1 --json databaseId --jq '.[].databaseId')
  if [ -z "$run" ]; then
    echo "error: いまの commit ($head) で撮った画像がありません。push して scripts/update-visual.sh --take を実行し、終わってからもう一度実行してください。" >&2
    exit 1
  fi
  fetched=$(mktemp -d)
  gh run download "$run" --name visual --dir "$fetched" || {
    echo "error: 実行 $run から画像を取れませんでした。PR の CI なら、visual ジョブが終わるまで待ってください (gh run watch $run)。" >&2
    exit 1
  }
  [ -d apps/desktop/node_modules ] || (cd apps/desktop && npm ci)
  # CI が同じと言う画像 (わずかな色の揺れ) は、前の基準のまま残す。
  node apps/desktop/visual/adoptPictures.ts "$fetched/out" "$baseline"
  rm -rf "$fetched"
  git status --short "$baseline"
  echo "ok: 基準の画像を CI ($run) のものにしました。画像を見て、意図どおりならコミットしてください。"
  exit 0
fi

AOTO_UPDATE_GUI_SCRIPTS=1 cargo test -q -p aoto-harness --test gui_scripts -- --exact gui_scripts_match_the_model
cargo test -q -p aoto-harness --test gui_scripts
AOTO_UPDATE_GUI_SCRIPTS=1 cargo test -q -p aoto-harness --test gui_dialogs -- --exact the_dialog_scripts_match_what_the_app_answers
# 音声の台本は、アプリ本体 (macOS でだけビルドできる) の音声の持ち主が作る。
if [ "$(uname)" = "Darwin" ]; then
  AOTO_UPDATE_GUI_SCRIPTS=1 cargo test -q -p aoto-desktop -- --exact audio_tests::screenshots::the_audio_script_for_the_screenshots_matches_the_controller
else
  echo "注意: 音声の台本 (apps/desktop/visual/scripts/audio.ts) は、この OS では作り直しません (macOS で実行してください。CI の desktop が検査します)。"
fi
[ -d apps/desktop/node_modules ] || (cd apps/desktop && npm ci)
# 機能地図を先に作り直す。画面を撮る検査 (tour) は機能地図を読むので、同時に走らせると古い地図と突き合わせて落ちる。
(cd apps/desktop && npx playwright install chromium --only-shell && npm run visual:update -- --project=map && npm run visual:update)
git status --short apps/desktop/visual/scripts docs/feature-map.md "$baseline"
if [ "$(uname)" != "Linux" ]; then
  echo "注意: 台本と機能地図を作り直しました。基準の画像はこの OS では作りません (見るだけなら apps/desktop/visual/out/)。"
  echo "      commit / push して scripts/update-visual.sh --take、撮り終わったら --from-ci で基準を置き換えてください (PR はそのあとで)。"
fi
