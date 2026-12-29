# トラックの並びの見本。動かす・複製する・消す段が、グループごとのものも、履歴 (Undo・Redo の両方) に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a track-add Bass
a group-add Band
a return-add Space
a scene-add One
a track-set-output 1 3
a send-set 1 4 -12
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a clip-set 2 1 Low
a arrange-add 1 1 0
a device-insert 2 6 compressor
a device-set-key 2 6 1
a track-move 2 1
a track-move 4 1
a track-duplicate 3
a track-move 5 1
a track-remove 3
a track-move 1 3
a undo
a undo
a track-move 1 2
a undo
