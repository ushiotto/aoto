# 録音待ちのオーディオトラックの見本。いまの状態にも、Undo と Redo にも (アームする・外す・アームしたトラックごと消す) 入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a scene-add One
a audio-track-add Voice
a audio-track-add Guitar
a audio-track-add Spare
a track-set-arm 1 true
a track-set-arm 2 true
a track-set-arm 3 true
a track-set-arm 3 false
a track-set-arm 4 true
a track-remove 4
a tempo-set 97
a track-set-arm 3 true
a undo
a undo
