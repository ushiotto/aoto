# 1,024 拍より長い音のクリップの見本。長さと、その先の線の点が、いまのトラックにも、履歴 (置く・長さ・線・曲へ写す・トラックごと消す。
# Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
H=1111111111111111111111111111111111111111111111111111111111111111
a audio-track-add Set
a audio-track-add Other
a scene-add One
a asset-add set.wav "sha256:$H:1036800044" 2 48000 172800000
a clip-set-audio 1 1 1 Set
a envelope-set 1 1 track_mix/volume_db 0:0 7000:-6
a clip-set-length 1 1 16384
a envelope-set 1 1 track_mix/pan 0:0 16384:0.5
a arrange-add 1 1 0
a clip-set-audio 2 1 1 Copy
a track-remove 2
a clip-set-length 1 1 1000
a envelope-set 1 1 track_mix/pan 0:0 12:0.5
a clip-set-length 1 1 9000
a undo
a undo
