# 入力の音を聞くことにしたオーディオトラックの見本。いまの状態にも、Undo と Redo にも (選ぶ・替える・やめる・トラックごと消す) 入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a scene-add One
a audio-track-add Voice
a audio-track-add Guitar
a audio-track-add Spare
a track-set-monitor 2 auto
a track-set-arm 2 true
a track-set-monitor 3 auto
a track-set-monitor 3 in
a track-set-monitor 4 in
a track-remove 4
a tempo-set 97
a track-set-monitor 3 off
a undo
a undo
