# 音声ファイルから作った表 (own) を鳴らすウェーブテーブルの見本。音声ファイルは参照だけ (開くと、どのファイルもない)。表にする音を選ぶ・替える・
# 外す、aoto の表に替えて戻す、トラックごと写す・消す、アセットごと消す変更が、Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
sha() { printf "sha256:%064d:%d" "$1" "$2"; }
a track-add Teeth
a track-add Saw
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 36 0 2
a asset-add teeth.wav "$(sha 1 65580)" 1 44100 16384
a asset-add cycle.wav "$(sha 2 2444)" 1 48000 600
a asset-add loop.wav "$(sha 3 192044)" 2 48000 48000
a track-set-table 1 1
a device-set-param 1 1 wt_position 0.4
a track-set-table 1 2
a device-set-param 1 1 wt_table comb
a device-set-param 1 1 wt_table own
a track-set-sample 1 3
a device-set-param 1 1 instrument wavetable
a track-duplicate 1
a track-remove 2
a undo
a track-set-table 3 1
a track-clear-table 3
a asset-remove 1
a undo
a track-set-table 3 1
a undo
