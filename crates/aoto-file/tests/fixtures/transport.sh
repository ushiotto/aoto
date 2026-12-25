set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Bass
a clip-set 1 1 Riff
a note-add 1 1 41 0 0.5
a time-signature-set 7 8
a loop-set 2:1 3:4:120
a loop-set-enabled true
a punch-set 1.5 9
a punch-set-enabled true
a metronome-set-enabled true
a metronome-set-level -- -6.5
a count-in-set 2
a tempo-set 133
a time-signature-set 3 4
a loop-set-enabled false
a undo
a undo
