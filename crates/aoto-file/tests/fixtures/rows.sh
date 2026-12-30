# シーンのフォローアクションの見本。付ける・替える・外す段と、付いたシーンを複製する・消す段が、履歴 (Undo・Redo の両方) に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a scene-add One
a scene-add Two
a scene-add Three
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a clip-set 1 2 Low
a clip-set 1 3 End
a scene-set-follow 1 4 bars next
a scene-set-follow 2 3 beats any 2 3 1
a scene-set-follow 3 1 bars 1
a scene-duplicate 2
a scene-set-follow 1 8 bars stop
a scene-remove 4
a scene-clear-follow 2
a undo
a undo
