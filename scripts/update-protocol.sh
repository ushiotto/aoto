#!/bin/sh
# アプリと CLI が交わす JSON の形の指紋 (crates/aoto-ipc/tests/protocol.fingerprint) を書き直す。
# 形を変えて、crates/aoto-ipc/src/lib.rs の PROTOCOL_VERSION を上げたあとにだけ実行する
# (上げていなければ、書き直さずに落ちる)。
set -eu
cd "$(dirname "$0")/.."
./scripts/gen-types.sh
AOTO_UPDATE_PROTOCOL=1 cargo test -q -p aoto-ipc --test protocol the_wire_shape
cargo test -q -p aoto-ipc --test protocol
git status --short crates/aoto-ipc/tests/protocol.fingerprint
