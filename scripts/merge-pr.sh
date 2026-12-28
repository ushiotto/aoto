#!/bin/sh
# プルリクエストをマージする唯一の入口 (squash)。
#
#   scripts/merge-pr.sh <番号>
#
# 次のすべてが成り立つときだけマージする:
#   1. PR の先頭の commit が、いまの main の先頭を含んでいる
#   2. その commit そのものに対して、CI の ci-ok が成功している
#   3. main が、Apple シリコンの検査 (マージのあとに動く) で落ちたままになっていない。落ちていたら、
#      自分の先頭の commit でその検査が通っている PR (直す PR) だけを通す (scripts/ci-arm64.py)
# 古い main に対して通った CI を根拠にマージすると、別々には通る 2 つの PR が合わさって main が壊れる。
set -eu

[ $# -eq 1 ] || {
  echo "使い方: scripts/merge-pr.sh <PR の番号>" >&2
  exit 2
}
pr=$1

state=$(gh pr view "$pr" --json state,isDraft,baseRefName --jq '"\(.state) \(.isDraft) \(.baseRefName)"')
[ "$state" = "OPEN false main" ] || {
  echo "error: PR #$pr はマージできる状態ではありません (状態・下書きか・マージ先: $state)。開いていて、下書きではなく、main 向けの PR だけをマージします。" >&2
  exit 1
}
head=$(gh pr view "$pr" --json headRefOid --jq .headRefOid)
branch=$(gh pr view "$pr" --json headRefName --jq .headRefName)

behind=$(gh api "repos/{owner}/{repo}/compare/main...$head" --jq .behind_by)
[ "$behind" = 0 ] || {
  cat >&2 <<MESSAGE
error: PR #$pr ($head) は、いまの main の先頭を含んでいません (main が $behind commit 先に進んでいます)。
この PR の CI は古い main に対して通ったものなので、マージしません。直し方:
  git switch $branch && git fetch origin && git merge origin/main
  scripts/check.sh && git push
push したあと、新しい commit で CI (ci-ok) が通ってから、もう一度 scripts/merge-pr.sh $pr を実行してください。
MESSAGE
  exit 1
}

ci=$(gh api "repos/{owner}/{repo}/commits/$head/check-runs?check_name=ci-ok&filter=latest" \
  --jq '[.check_runs[] | "\(.status)/\(.conclusion)"] | join(" ")')
[ "$ci" = "completed/success" ] || {
  cat >&2 <<MESSAGE
error: PR #$pr の先頭の commit ($head) で、CI の ci-ok が成功していません (いまの状態: ${ci:-まだ始まっていない})。
  - 実行中なら、終わるまで待つ: gh pr checks $pr --watch
  - 失敗しているなら、原因を直して push する (失敗の中身: gh pr checks $pr)
ci-ok が成功してから、もう一度 scripts/merge-pr.sh $pr を実行してください。
MESSAGE
  exit 1
}

"$(dirname "$0")/ci-arm64.py" gate "$head"

# 検査したあとに push されていたら、gh がマージを断る。
gh pr merge "$pr" --squash --match-head-commit "$head"
