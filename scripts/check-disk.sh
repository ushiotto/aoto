#!/bin/sh
# ディスクの空きが足りるか。scripts/check.sh が、始めに 1 度呼ぶ。
#
# 空きがないときのビルドは、原因の分かりにくい落ち方をする (#314)。いっぱいになる前に、何を消せばよいかを言って止まる。
# 何も消さない: target/ でも、使っているのは自分だけとは限らない。
set -eu
cd "$(dirname "$0")/.."

NEEDED=15 # GB。これより少なければ止まる
ROOMY=60  # GB。これより多く空いていれば、target/ の大きさは測らない (測るのに数秒かかる)
LARGE=40  # GB。target/ がこれより大きければ、知らせる

# GitHub の runner は毎回新しく、消すものもない。
[ -z "${GITHUB_ACTIONS-}" ] || exit 0

target=${CARGO_TARGET_DIR:-target}
free=$(df -Pk . | awk 'NR == 2 { print int($4 / 1000000) }')
[ "$free" -lt "$ROOMY" ] || exit 0

used=0
[ ! -d "$target" ] || used=$(du -sk "$target" | awk '{ print int($1 / 1000000) }')
how="まず scripts/trim-target.py --remove (古いビルドだけ。付けなければ、どれだけ空くかを言うだけ)。足りなければ cargo clean --profile fast (最適化つきのビルドだけ。大きいのは、たいていこれ)、--profile dev (最適化なしだけ)、cargo clean (全部)。どれも、この作業場所の target/ だけを消し、次のビルドは初めからになる"
if [ "$free" -lt "$NEEDED" ]; then
  echo "error: ディスクの空きが $free GB しかありません ($NEEDED GB は要ります)。ビルドの途中でいっぱいになると、別の理由に見える落ち方をします。" >&2
  echo "       この作業場所の $target は $used GB です。空けるには: ${how}。" >&2
  exit 1
fi
if [ "$used" -ge "$LARGE" ]; then
  echo "注意: $target が $used GB あります (ディスクの空きは $free GB)。空けるには: ${how}。" >&2
fi
