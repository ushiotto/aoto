set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a scene-add Drop
a track-add Bass
a clip-set 1 1 Riff
a clip-set-length 1 1 3
a note-add 1 1 41 0 0.5
a clip-set 1 2 Fill
a launch-set-quantize four_bars
a launch-set-empty-slots leave
a clip-set-launch-mode 1 1 toggle
a clip-set-launch-quantize 1 1 quarter
a clip-set-launch-quantize 1 2 none
a clip-clear 1 2
a clip-set-launch-quantize 1 1
a launch-set-quantize half
a undo
a undo
