# ドラムのパッドの見本。いまの状態 (ドラムのトラックと、ほかの音源のうしろに隠れたパッド) にも、履歴 (足す・消す・全部消す・名前・ノートと強さ・
# 音・つまみ、トラックごと消す。Undo・Redo の両方) にも入っている。音声ファイルは参照だけ (開くと、どのファイルもない)。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
sha() { printf "sha256:%064d:%d" "$1" "$2"; }
a track-add Kit
a track-add Hidden
a track-add Gone
a scene-add One
a clip-set 1 1 Beat
a note-add 1 1 36 0 0.25
a note-add 1 1 38 1 0.25 90
a asset-add kick.wav "$(sha 1 96044)" 1 48000 48000
a asset-add snare.wav "$(sha 2 88244)" 2 44100 22050
a pad-add 1 38 2
a pad-add 1 36 1 --high 80
a pad-add 1 36 1 --low 81 --name "Kick hard"
a pad-add 1 42
a device-set-param 1 pad:1 pad_pan -- -0.25
a device-set-param 1 pad:2 smp_gain_db 3
a device-set-param 1 pad:4 pad_choke 1
a device-set-param 1 pad:4 pad_mute enabled
a pad-rename 1 4 "Closed hat"
a pad-set-keys 1 3 40
a pad-set-keys 1 3 40 --low 10 --high 120
a pad-set-sample 1 4 2
a pad-set-sample 1 4
a pad-remove 1 4
a undo
a pad-add 2 60 1
a device-set-param 2 1 instrument kick
a pad-add 3 60 2
a track-remove 3
a pads-clear 1
a undo
a undo
