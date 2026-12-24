#!/bin/sh
# Claude Code がファイルを書き換えた直後に整形する (.claude/settings.json の PostToolUse)。
# 整形できなくても編集は止めない (書きかけで構文が壊れていることがある)。整形漏れは pre-commit と CI が止める。
command -v jq >/dev/null || exit 0
file=$(jq -r '.tool_input.file_path // empty')
root=${CLAUDE_PROJECT_DIR:-$(git rev-parse --show-toplevel 2>/dev/null)} || exit 0
case "$file" in
  "$root"/*.rs)
    (cd "$root" && cargo fmt --all) >/dev/null 2>&1
    ;;
  "$root"/apps/desktop/*.ts | "$root"/apps/desktop/*.tsx | "$root"/apps/desktop/*.css)
    # フロントエンドに prettier が入っているときだけ。
    prettier="$root/apps/desktop/node_modules/.bin/prettier"
    [ -x "$prettier" ] && (cd "$root/apps/desktop" && "$prettier" --write "$file") >/dev/null 2>&1
    ;;
esac
exit 0
