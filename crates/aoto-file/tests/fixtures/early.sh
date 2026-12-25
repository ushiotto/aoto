set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a scene-add Drop
a track-add Bass
a track-add Lead
a device-set-param 1 5 gain_db -- -3
a device-set-param 1 2 drive_db 18
a clip-set 1 1 Riff
a note-add 1 1 41 0 0.5
a note-add 1 1 44 1.5 0.25 90
a clip-set-length 1 1 8
a clip-set 2 2 Scream
a note-add 2 2 77 0.25 2
a tempo-set 174
a track-rename 2 Acid
a device-set-param 2 5 gain_db 6
a undo
a undo
