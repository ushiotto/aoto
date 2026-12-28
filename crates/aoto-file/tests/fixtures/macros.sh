# マクロのあるラックの見本。いまの状態にも、履歴 (置く・先のデバイスを抜く・ラックの外へ出す・ラックごと消す。Undo・Redo の両方) にも、
# トラックとマスターのマクロが入っている。
#
# マクロを作るコマンドは、まだない (#40)。ラックを置く 2 段だけは、保存したファイルに jq で書き足す。そのあとのコマンドが、検査して保存し直す。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
# rack <持ち主の場所> <持ち主の ID> <先頭のデバイス (0 始まり)> <マクロ 2 つの先>: 3 つのデバイスを 2 本のチェーンに。マクロは 3 つで、終わりの 1 つは先がない。
# 先は [ラックの中の何番め, パラメータ, from, to]。
rack() {
  jq -c --argjson path "$1" --argjson host "$2" --argjson first "$3" --argjson aims "$4" '
    .payload |= (
      .next_id as $id
      | getpath($path) as $own
      | [$own.devices[$first:$first + 3][].id] as $in
      | [$aims[] | map({device: $in[.[0]], param: .[1], from: .[2], to: .[3]})] as $targets
      | [{id: $id, chains: [
          {id: ($id + 1), name: "Clean", gain_db: 0.0, muted: false, devices: $in[:2]},
          {id: ($id + 2), name: "Dirt", gain_db: -6.5, muted: false, devices: $in[2:]}
        ], macros: [
          {id: ($id + 3), name: "Open", value: 0.25, targets: $targets[0]},
          {id: ($id + 4), name: "", value: 1.0, targets: $targets[1]},
          {id: ($id + 5), name: "Spare", value: 0.0, targets: []}
        ]}] as $racks
      | setpath($path + ["racks"]; $racks)
      | .history.undo += [{position: .history.next_position,
          changes: [{type: "racks", track_id: $host, before: [], after: $racks}]}]
      | .history.next_position += 1
      | .next_id += 6
      | .revision += 1
    )' "$OUT" >"$OUT.new"
  mv "$OUT.new" "$OUT"
}
a track-add Keys
a device-insert master 1 gain
a device-insert master 2 eq
a device-insert master 3 reverb
rack '["project", "tracks", 0]' "$(jq '.payload.project.tracks[0].id' "$OUT")" 2 \
  '[[[0, "crush_rate_hz", 48000.0, 2000.0], [1, "cutoff_hz", 200.0, 8000.0], [2, "gain_db", -6.0, 0.0]], [[1, "resonance", 0.0, 0.75]]]'
rack '["project", "master"]' '"master"' 0 \
  '[[[0, "gain_db", 0.0, -12.0], [1, "eq_bell1_db", -3.0, 3.0], [2, "reverb_mix", 0.0, 0.5]], [[2, "reverb_decay_s", 1.0, 10.0]]]'
a device-remove 1 3
a device-move master 1 3 --chain none
a rack-remove master 1
a undo
