#!/bin/sh
# CI のすべてのジョブが必要な検査を済ませたか。ci-ok ジョブが呼ぶ。
#   NEEDS              toJSON(needs)
#   GITHUB_EVENT_NAME  GITHUB_REF  (GitHub が入れる)
#
# どのジョブも success でなければならない。例外は 2 つだけ:
#   - desktop-proof は、main への push 以外では動かない (skipped でなければならない)
#   - desktop と bench は、main への push で、desktop-proof が成功して verified と答えたときだけ、skipped でもよい
# test は組に分けて動かす (matrix)。result は全部の組をまとめたもので、1 つでも落ちるか打ち切られれば success にならない。
# 組の書き忘れは、test-complete (動いたテストを合わせて全部の一覧と比べる) が見つける。どちらも、なければ通さない。
set -eu

main_push=false
if [ "${GITHUB_EVENT_NAME:-}" = push ] && [ "${GITHUB_REF:-}" = refs/heads/main ]; then main_push=true; fi

printf '%s' "$NEEDS" | jq -r '
  to_entries[] | "\(.key): \(.value.result)",
  (select(.value.outputs.evidence? != null) | "  \(.value.outputs.evidence)")'

if ! printf '%s' "$NEEDS" | jq -e --argjson main_push "$main_push" '
  (."desktop-proof" | .result == "success" and .outputs.decision == "verified") as $verified
  | has("desktop") and has("bench") and has("desktop-proof") and has("test") and has("test-complete") and all(to_entries[];
      if .key == "desktop-proof" then .value.result == (if $main_push then "success" else "skipped" end)
      elif (.key == "desktop" or .key == "bench") and .value.result == "skipped" then $verified
      else .value.result == "success" end)' > /dev/null; then
  cat >&2 <<'MESSAGE'
error: 必要な検査が済んでいないジョブがあります (上の一覧で success でないもの)。
  - failure: そのジョブのログを見て、原因を直す
  - cancelled: 打ち切られただけで、検査は済んでいない。ジョブを再実行する (gh run rerun <実行の番号> --failed)
  - desktop と bench の skipped: 認めるのは、main への push で desktop-proof が verified と答えたときだけ
MESSAGE
  exit 1
fi
echo "ok: 必要な検査はすべて済んでいます"
