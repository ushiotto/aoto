set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Drop
a track-add Kick
a track-add Bass
a group-add Drums
a group-add All
a return-add Room
a return-add Dirt
a clip-set 1 1 Four
a note-add 1 1 33 0 0.5
a clip-set 2 1 Riff
a note-add 2 1 41 0.5 0.5
a device-insert 5 1 filter
a device-insert 3 1 saturator
a track-set-output 1 3
a track-set-output 3 4
a send-set 1 5 -6
a send-set 2 5 -12
a send-set 2 6 -3
a send-set-pre 2 6 true
a send-set 5 6 -9
a track-remove 5
a undo
a track-remove 4
a undo
a send-remove 2 5
a track-set-output 1
a undo
a undo
