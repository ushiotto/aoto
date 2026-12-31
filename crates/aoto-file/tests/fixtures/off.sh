# オフにしたトラックの見本。いまの状態にも、Undo と Redo にも (オフにする・戻す・オフのトラックごと消す・オフの切り替えの割り当て) 入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Lead
a scene-add One
a clip-set 1 1 Line
a note-add 1 1 60 0 1
a group-add Bus
a track-add Spare
a track-set-off 1 true
a track-set-off 2 true
a track-set-off 3 true
a mapping-add 1/note/20 track_off/1
a track-remove 3
a track-set-off 2 false
a tempo-set 97
a track-set-off 2 true
a undo
a undo
