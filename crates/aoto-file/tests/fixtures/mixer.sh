set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Kick
a track-add Bass
a track-add Hats
a device-set-param 1 1 instrument kick
a clip-set 1 1 Four
a note-add 1 1 36 0 0.25
a clip-set 2 1 Riff
a note-add 2 1 41 0 2
a clip-set 3 1 Ticks
a note-add 3 1 90 0.5 0.1
a track-set-mix 1 volume_db -- -4.5
a track-set-mix 2 pan -- -0.25
a track-set-mix 3 pan 1
a track-set-solo 1 true
a track-set-solo 2 true
a track-set-mute 2 true
a track-set-arm 3 true
a master-set-volume -- -2
a track-remove 3
a track-set-mix 1 volume_db 1.5
a undo
a undo
