set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a scene-add Build
a scene-add Drop
a track-add Kick
a track-add Bass
a track-add Hats
a device-set-param 1 1 instrument kick
a device-set-param 3 1 instrument hat
a clip-set 1 1 Four
a note-add 1 1 36 0 0.25
a note-add 1 1 36 1 0.25
a note-add 1 1 36 2 0.25
a note-add 1 1 36 3 0.25 90
a clip-set 2 3 Reese
a clip-set-length 2 3 8
a note-add 2 3 41 0 3.5
a note-add 2 3 44 4 1.5 70
a note-move 2 3 2 43 4.5
a note-set-length 2 3 1 3.75
a note-set-velocity 2 3 1 127
a device-set-param 2 5 gain_db 9
a device-set-param 2 2 drive_db 30
a device-set-param 2 2 distortion clip
a device-set-param 2 3 crush_bits 6
a device-set-param 2 3 crush_rate_hz 8000
a device-set-param 2 4 filter lowpass
a device-set-param 2 4 cutoff_hz 432.1
a device-set-param 2 4 resonance 0.85
a clip-set 3 3 Ticks
a note-add 3 3 90 0.5 0.1 64
a tempo-set 174.5
a track-rename 2 Reese
a device-set-param 1 5 gain_db -- -1.5
a track-remove 3
a undo
a undo
