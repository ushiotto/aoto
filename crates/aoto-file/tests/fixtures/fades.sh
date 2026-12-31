# 曲の配置のフェードの見本。フェードが、いまのトラックにも、履歴 (付ける・替える・外す・フェードの途中で分ける・上書きで切る・縮める・
# 写す・別のトラックへ・トラックごと消す。Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
H=1111111111111111111111111111111111111111111111111111111111111111
a track-add Keys
a audio-track-add Loops
a audio-track-add Other
a scene-add One
a asset-add break.wav "sha256:$H:384044" 2 48000 48000
a clip-set-audio 2 1 1 Break
a clip-set-length 2 1 2
a arrange-add 2 1 0 --length=16
a arrange-fade 2 1 --fade-in=3 --fade-out=1.5
a arrange-fade 2 1 --fade-in=2
a arrange-split 2 1 15
a arrange-duplicate 2 1 --at=20
a arrange-trim 2 3 21 23
a arrange-add 2 1 4 --length=2
a arrange-fade 2 2 --fade-out=0.5
a arrange-fade 2 2 --fade-out=0
a arrange-move 2 1 8 --to-track=3
a arrange-fade 3 1 --fade-in=0.25 --fade-out=0.25
a arrange-add 2 1 40
a arrange-fade 2 5 --fade-in=0.5
a track-remove 3
a arrange-fade 2 1 --fade-out=1
a arrange-split 2 5 40.25
a undo
a undo
