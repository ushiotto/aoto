#!/bin/sh
# PR の本文 (環境変数 PR_BODY) に「## 検証」があり、実行したコマンドが書いてあるかを見る。
# 手元で試す: PR_BODY="$(gh pr view --json body -q .body)" scripts/check-pr-body.sh
set -eu

# 「## 検証」から次の見出しまで。テンプレートの説明 (<!-- -->) は中身に数えない。
section=$(printf '%s\n' "${PR_BODY:-}" | tr -d '\r' | awk '
  /^## / { inside = ($0 ~ /^## 検証/) ; next }
  inside { print }
' | sed -e 's/<!--.*-->//g' -e '/<!--/,/-->/d')

if ! printf '%s' "$section" | grep -q '`'; then
  cat >&2 <<'MESSAGE'
error: PR の本文に「## 検証」がないか、実行したコマンドが書かれていません。

「## 検証」という見出しの下に、実際に実行したコマンドを `...` で囲んで書き、その結果を添えてください。
  - コードを変えた: `scripts/check.sh` の結果
  - 音を変えた: `aoto render out.wav --scene 1` が返した JSON (ピーク・RMS・0 dB 超えサンプル数) と、音の指紋の差分
  - 画面を変えた: スクリーンショット
書き方は .github/pull_request_template.md にあります。
MESSAGE
  exit 1
fi
echo "ok: 検証が書かれています"
