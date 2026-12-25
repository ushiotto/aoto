# フォローアクションを変えた履歴を持つ見本。クリップを消して、名指ししていた設定が「何もしない」になった段も入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add One
a scene-add Two
a scene-add Three
a track-add Bass
a clip-set 1 1 A
a clip-set 1 2 B
a clip-set 1 3 C
a clip-set-length 1 2 1.5
a note-add 1 1 41 0 0.5
a note-add 1 2 44 0.5 0.5
a note-add 1 3 48 1 0.5
a clip-set-follow 1 1 1 loops next
a clip-set-follow 1 2 2 loops 3 60 any 40
a clip-set-follow 1 3 2 bars 1 100 stop 5
a clip-set-follow 1 1 4 beats other 1 again 1
a clip-clear 1 3
a undo
a clip-clear-follow 1 1
a clip-set-follow 1 2 1 bars first
a undo
a undo
