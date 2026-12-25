# サンプラーを使う見本。音声ファイルは参照だけ (開くと、どのファイルもない)。サンプルを選ぶ・替える・外す、設定を変える、
# トラックごと消す変更が、Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
sha() { printf "sha256:%064d:%d" "$1" "$2"; }
a track-add Keys
a track-add Break
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a note-add 1 1 67 1 2
a asset-add piano.wav "$(sha 1 384044)" 2 48000 48000
a asset-add break.wav "$(sha 2 176444)" 2 44100 44100
a asset-add vinyl.wav "$(sha 3 2044)" 1 44100 1000
a track-set-sample 1 1
a device-set-param 1 1 smp_root 62
a device-set-param 1 1 smp_fine -12.5
a device-set-param 1 1 smp_loop enabled
a device-set-param 1 1 smp_loop_start 0.25
a device-set-param 1 1 smp_loop_end 0.75
a device-set-param 1 1 smp_attack_ms 3.5
a device-set-param 1 1 smp_release_ms 120
a track-set-sample 2 2
a device-set-param 2 1 smp_mode one_shot
a device-set-param 2 1 smp_reverse enabled
a device-set-param 2 1 smp_start 0.1
a device-set-param 2 1 smp_gain_db -4.5
a track-set-sample 2 3
a track-remove 2
a undo
a track-clear-sample 1
a track-set-sample 1 1
a device-set-param 1 1 instrument kick
a device-set-param 1 1 instrument sampler
a track-set-sample 1 3
a undo
