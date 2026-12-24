set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a scene-add Drop
a track-add Bass
a track-add Lead
a track-set-gain 1 -- -3
a track-set-drive 1 18
a clip-set 1 1 Riff
a note-add 1 1 41 0 0.5
a note-add 1 1 44 1.5 0.25 90
a clip-set-length 1 1 8
a clip-set 2 2 Scream
a note-add 2 2 77 0.25 2
a tempo-set 174
a scene-launch 1
a track-rename 2 Acid
a track-set-gain 2 6
a undo
a undo
