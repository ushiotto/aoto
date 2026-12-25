#!/bin/sh
# CI のすべてのジョブが必要な検査を済ませたか。ci-ok ジョブが呼ぶ。
#   NEEDS              toJSON(needs)
#   GITHUB_EVENT_NAME  GITHUB_REF  (GitHub が入れる)
#
# どのジョブも success でなければならない。例外は 2 つだけ:
#   - desktop-proof は、main への push 以外では動かない (skipped でなければならない)
#   - desktop は、main への push で、desktop-proof が成功して verified と答えたときだけ、skipped でもよい
set -eu

main_push=false
if [ "${GITHUB_EVENT_NAME:-}" = push ] && [ "${GITHUB_REF:-}" = refs/heads/main ]; then main_push=true; fi

printf '%s' "$NEEDS" | jq -r '
  to_entries[] | "\(.key): \(.value.result)",
  (select(.key == "desktop-proof" and .value.outputs.evidence != null) | "  \(.value.outputs.evidence)")'

if ! printf '%s' "$NEEDS" | jq -e --argjson main_push "$main_push" '
  (."desktop-proof" | .result == "success" and .outputs.decision == "verified") as $verified
  | has("desktop") and has("desktop-proof") and all(to_entries[];
      if .key == "desktop-proof" then .value.result == (if $main_push then "success" else "skipped" end)
      elif .key == "desktop" and .value.result == "skipped" then $verified
      else .value.result == "success" end)' > /dev/null; then
  cat >&2 <<'MESSAGE'
error: 必要な検査が済んでいないジョブがあります (上の一覧で success でないもの)。
  - failure: そのジョブのログを見て、原因を直す
  - cancelled: 打ち切られただけで、検査は済んでいない。ジョブを再実行する (gh run rerun <実行の番号> --failed)
  - desktop の skipped: 認めるのは、main への push で desktop-proof が verified と答えたときだけ
MESSAGE
  exit 1
fi
echo "ok: 必要な検査はすべて済んでいます"
