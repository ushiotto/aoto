#!/bin/sh
# main への push で、ci.yml の desktop と bench のジョブ (Intel) を省いてよいか (同じ tree がもう通っているか) を決める。
# Apple シリコンの検査 (desktop-arm64.yml) は PR で動かないので、ここでは扱わない: main でいつも動かす。
# CI の desktop-proof ジョブが呼ぶ。読むだけなので、手元でも過去の commit に対して試せる:
#
#   GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/main GITHUB_REPOSITORY=ushiotto/aoto \
#     GITHUB_SHA="$(git rev-parse origin/main)" scripts/ci-desktop-proof.sh
#
# 答えは decision=verified (省く) か decision=run (実行する)。証拠が 1 つでも欠けたら run。
#
# 証拠にするのは、次のすべてを満たす desktop ジョブだけ:
#   1. このリポジトリの ci.yml の pull_request の実行で、ブランチもこのリポジトリのもの (fork は数えない)
#   2. その実行の最新の試行で、desktop ジョブ自身と bench ジョブの結果が success
#   3. 実際に checkout された commit の tree が、この commit の tree と同じ
#      pull_request の実行が検査するのは、ブランチの先頭 (H) ではなく、GitHub が作ったマージ commit (M)。
#      H の tree が同じでも、M の tree は、その時の base しだいで違う。そこで、M の SHA をジョブのログ
#      (actions/checkout の fetch の行) から取り、M の tree を GitHub に聞いて比べる。M の 2 番めの親が
#      H であることも見る。tree が同じなら、.github/ も scripts/ も同じなので、検査の中身も同じ。
#
# キャッシュ: ブランチが復元できるのは main が保存したキャッシュだけなので、main で省き続けると古くなる。
# main で最後に desktop が成功した commit (L) から見て、次のどれかなら、証拠があっても実行する:
#   - キャッシュの鍵を決めるファイル (CACHE_INPUTS) が変わった
#   - L の実行から CACHE_MAX_DAYS 日が過ぎた (GitHub は 7 日使われないキャッシュを消す)
#   - L が使った (保存したか復元した) macOS の Rust のキャッシュが、main に残っていない
set -eu
cd "$(dirname "$0")/.."

WORKFLOW=.github/workflows/ci.yml
CACHE_KEY=v0-rust-desktop-Darwin-
CACHE_MAX_DAYS=7

decide() {
  echo "decision: $1"
  echo "$2"
  if [ -n "${GITHUB_OUTPUT:-}" ]; then
    printf 'decision=%s\nevidence=%s\n' "$1" "$2" >> "$GITHUB_OUTPUT"
  fi
  exit 0
}
run() { decide run "desktop を実行します: $1"; }

api() { gh api "repos/$GITHUB_REPOSITORY/$1"; }

# gh の新しい版は、色の制御文字を含むログを、この指定がないと出さない。古い版にはこの指定がない。
job_log() {
  gh api --allow-escape-sequences "repos/$GITHUB_REPOSITORY/actions/jobs/$1/logs" 2>/dev/null ||
    api "actions/jobs/$1/logs"
}

# 実行 (run) の最新の試行の desktop と bench のジョブが成功していれば、desktop の「ID 開始時刻」、していなければ空。
# どちらかがちょうど 1 つでなければ失敗する。
successful_desktop() {
  api "actions/runs/$1/jobs?filter=latest&per_page=100" | jq -er --argjson run "$1" --arg head "$2" '
    def only($name): [.jobs[] | select(.name == $name)]
      | if length == 1 then .[0] else error("\($name) のジョブが 1 つに決まりません") end;
    [only("desktop"), only("bench")]
    | if all(.[]; .run_id == $run and .head_sha == $head and .status == "completed" and .conclusion == "success")
      then .[0] | "\(.id) \(.started_at)" else "" end'
}

[ "${GITHUB_EVENT_NAME:-}" = push ] || run "push ではありません (${GITHUB_EVENT_NAME:-なし})"
[ "${GITHUB_REF:-}" = refs/heads/main ] || run "main ではありません (${GITHUB_REF:-なし})"
tree=$(git rev-parse --verify --quiet "$GITHUB_SHA^{tree}") || run "commit $GITHUB_SHA の tree が分かりません"

# --- 同じ tree の desktop が成功しているか ---

runs=$(api "actions/workflows/ci.yml/runs?event=pull_request&per_page=100") || run "PR の実行の一覧を取れません"
candidates=$(printf '%s' "$runs" | jq -er --arg repo "$GITHUB_REPOSITORY" --arg path "$WORKFLOW" --arg tree "$tree" '
  [.workflow_runs[]
    | select(.event == "pull_request" and .path == $path)
    | select(.repository.full_name == $repo and .head_repository.full_name == $repo)
    | select(.head_commit.tree_id == $tree)
    | "\(.id):\(.head_sha)"] | join(" ")') || run "PR の実行の一覧を読めません"
[ -n "$candidates" ] || run "tree $tree を検査した、このリポジトリの PR の実行がありません"

evidence=
for candidate in $candidates; do
  run_id=${candidate%%:*}
  head=${candidate#*:}
  job=$(successful_desktop "$run_id" "$head") || run "実行 $run_id の desktop ジョブを確かめられません"
  if [ -z "$job" ]; then
    echo "実行 $run_id (commit $head): desktop は成功していません"
    continue
  fi
  job=${job%% *}
  log=$(job_log "$job") || run "ジョブ $job のログを取れません"
  merge=$(printf '%s\n' "$log" |
    sed -nE 's#.* fetch .* origin \+([0-9a-f]{40}):refs/remotes/pull/[0-9]+/merge.*#\1#p' | sort -u)
  [ "$(printf '%s' "$merge" | wc -w | tr -d ' ')" = 1 ] && [ "${#merge}" = 40 ] ||
    run "ジョブ $job が検査した commit が、ログから 1 つに決まりません"
  tested=$(api "git/commits/$merge") || run "検査された commit $merge を取れません"
  if printf '%s' "$tested" | jq -e --arg tree "$tree" --arg head "$head" --arg merge "$merge" '
    .sha == $merge and .tree.sha == $tree and (.parents | length) == 2 and .parents[1].sha == $head' > /dev/null; then
    evidence="tree $tree は検査済み: commit $head (マージ $merge)、実行 ${run_id}、ジョブ $job"
    break
  fi
  echo "実行 $run_id (commit $head): 検査された commit $merge の tree が違います"
done
[ -n "$evidence" ] || run "tree $tree の desktop が成功した実行がありません"
echo "$evidence"

# --- main のキャッシュが古くならないか ---

runs=$(api "actions/workflows/ci.yml/runs?branch=main&per_page=30") || run "main の実行の一覧を取れません"
# この実行自身も一覧に載る。desktop はこの答えを待っていてまだジョブがないので、数えない。
candidates=$(printf '%s' "$runs" | jq -er --arg repo "$GITHUB_REPOSITORY" --arg path "$WORKFLOW" \
  --arg self "${GITHUB_RUN_ID:-}" '
  [.workflow_runs[]
    | select((.id | tostring) != $self)
    | select((.event == "push" or .event == "workflow_dispatch") and .path == $path)
    | select(.head_branch == "main" and .head_repository.full_name == $repo)
    | "\(.id):\(.head_sha)"] | join(" ")') || run "main の実行の一覧を読めません"

last=
for candidate in $candidates; do
  job=$(successful_desktop "${candidate%%:*}" "${candidate#*:}") ||
    run "main の実行 ${candidate%%:*} の desktop ジョブを確かめられません"
  if [ -n "$job" ]; then
    last=${candidate#*:}
    started=${job#* }
    break
  fi
done
[ -n "$last" ] || run "main の最近の実行に、desktop が成功したものがありません (キャッシュの更新)"

# CACHE_INPUTS: Rust のキャッシュの鍵 (Swatinem/rust-cache) と、npm のキャッシュの鍵になるもの。
# ci.yml はアクションの版とランナーを決める。
git diff --quiet "$last" "$GITHUB_SHA" -- Cargo.lock ':(glob)**/Cargo.toml' ':(glob)**/.cargo/**' \
  rust-toolchain.toml apps/desktop/package-lock.json "$WORKFLOW" 2>/dev/null ||
  run "main で最後に desktop が通った $last から、依存かツールの版が変わりました (キャッシュの更新)"

jq -ne --arg started "$started" --argjson days "$CACHE_MAX_DAYS" \
  'now - ($started | fromdateiso8601) < $days * 86400' > /dev/null ||
  run "main で最後に desktop が通ってから $CACHE_MAX_DAYS 日が過ぎました (キャッシュの更新)"

caches=$(api "actions/caches?ref=refs/heads/main&key=$CACHE_KEY&per_page=100") || run "キャッシュの一覧を取れません"
printf '%s' "$caches" | jq -e --arg key "$CACHE_KEY" --arg started "$started" '
  any(.actions_caches[];
    .ref == "refs/heads/main" and (.key | startswith($key)) and .last_accessed_at >= $started)' > /dev/null ||
  run "main の macOS の Rust のキャッシュ ($CACHE_KEY...) が残っていません (キャッシュの更新)"

echo "キャッシュ: main で最後に desktop が通った $last から、鍵になるファイルは同じです"
decide verified "$evidence"
