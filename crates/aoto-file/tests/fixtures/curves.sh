# 点のあいだの線が曲がる曲の見本。クリップ・曲・マスターの線に、曲がりを書く・替える・まっすぐに戻す・点ごと消す、時間を入れて線の途中で切る変更が、
# Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Riff
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 36 0 2
a envelope-set 1 1 track_mix/volume_db 0:-30:0.5 2:0:-0.75 4:-12
a envelope-set 1 song track_mix/pan 0:-1:1 8:1:-1 16:0
a envelope-set master song track_mix/volume_db 0:-60:-0.3 32:0
a envelope-set-point 1 song track_mix/pan 4:0.5:0.25
a envelope-set-point 1 1 track_mix/volume_db 2:0:linear
a envelope-remove-point 1 song track_mix/pan 2
a arrange-insert-time 2:1:0 4
a envelope-clear 1 1 track_mix/volume_db
a undo
a undo
