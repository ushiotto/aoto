# ラックの見本。いまの状態にも、履歴 (置く・中のデバイスを抜く・チェーンの中で動かす・最後のデバイスごと消える。Undo・Redo の両方) にも、
# トラックとマスターのラックが入っている。
#
# ラックを作るコマンドは、まだない (#40)。置く 2 段だけは、保存したファイルに jq で書き足す。そのあとのコマンドが、検査して保存し直す。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
# rack <持ち主の場所> <持ち主の ID> <先頭のデバイス (0 始まり)>: 2 本のチェーンに 2 つと 1 つ、空のチェーンが 1 本。
rack() {
  jq -c --argjson path "$1" --argjson host "$2" --argjson first "$3" '
    .payload |= (
      .next_id as $id
      | getpath($path) as $own
      | [$own.devices[$first:$first + 3][].id] as $in
      | [{id: $id, chains: [
          {id: ($id + 1), name: "Clean", gain_db: 0.0, muted: false, devices: $in[:2]},
          {id: ($id + 2), name: "Dirt", gain_db: -6.5, muted: true, devices: $in[2:]},
          {id: ($id + 3), name: "", gain_db: -12.0, muted: false, devices: []}
        ]}] as $racks
      | setpath($path + ["racks"]; $racks)
      | .history.undo += [{position: .history.next_position,
          changes: [{type: "racks", track_id: $host, before: [], after: $racks}]}]
      | .history.next_position += 1
      | .next_id += 4
      | .revision += 1
    )' "$OUT" >"$OUT.new"
  mv "$OUT.new" "$OUT"
}
a track-add Keys
a device-insert 1 6 eq
a device-insert 1 7 saturator
a device-insert master 1 gain
a device-insert master 2 eq
a device-insert master 3 reverb
rack '["project", "tracks", 0]' "$(jq '.payload.project.tracks[0].id' "$OUT")" 2
rack '["project", "master"]' '"master"' 0
a device-move 1 3 4
a device-insert 1 6 delay
a device-remove 1 5
a device-remove master 1
a device-remove master 1
a device-remove master 1
a undo
a undo
