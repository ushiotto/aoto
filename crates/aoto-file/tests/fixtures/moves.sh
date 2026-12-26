# クリップを移す・写す・複製する見本。別のトラックへ移す変更が、Undo と Redo の両方に入っている。
# 音声ファイルは参照だけ (開くと、どのファイルもない)。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
sha() { printf "sha256:%064d:%d" "$1" "$2"; }
a track-add Keys
a track-add Bass
a scene-add One
a scene-add Two
a scene-add Three
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a clip-set 1 2 Answer
a clip-set-follow 1 1 2 loops 2 60 1 40
a clip-duplicate 1 1
a clip-move 1 1 2 1
a clip-set-length 2 1 6
a clip-copy 2 1 2 3
a asset-add break.wav "$(sha 1 384044)" 2 48000 48000
a audio-track-add Loops
a audio-track-add Spare
a clip-set-audio 3 1 1 Break
a clip-set-region 3 1 100 40000
a clip-move 3 1 4 2
a clip-copy 4 2 3 1
a clip-move 2 1 1 1
a clip-move 1 2 2 2
a undo
a undo
