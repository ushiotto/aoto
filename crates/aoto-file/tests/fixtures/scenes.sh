# シーンの並びの見本。名前を変える・途中に挿す・動かす・複製する・消す段が、履歴 (Undo・Redo の両方) に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a track-add Bass
a scene-add One
a scene-add Two
a scene-add Three
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a clip-set 2 1 Low
a clip-set 1 3 End
a scene-insert 2 Between
a scene-rename 2 Bridge
a scene-move 1 4
a scene-duplicate 4
a scene-remove 2
a scene-rename 1 Start
a scene-move 4 1
a undo
a undo
