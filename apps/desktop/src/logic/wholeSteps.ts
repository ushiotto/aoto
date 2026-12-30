// 続けて動かすことのない操作の、ジェスチャーでの扱い (src/logic/gesture.ts の `STEPPED` の一部)。
/** どれも、1 回が 1 段。 */
export const WHOLE_STEPS = {
  // 曲の配置。続けて動かすもの (arrange_move・arrange_trim) は、gesture.ts。
  arrange_add: "once",
  arrange_duplicate: "once",
  arrange_offset: "once",
  arrange_remove: "once",
  arrange_scene: "once",
  arrange_split: "once",
  // ラックのマクロ。回すのだけは、続けて動かす (src/logic/gesture.ts)。
  macro_add: "once",
  macro_map: "once",
  macro_remove: "once",
  macro_rename: "once",
  macro_unmap: "once",
  // MIDI の割り当て。つまみを回して動かすほうの合言葉は、アプリが付ける (`midi:<番号>`: 画面の合言葉とは重ならない)。
  mapping_add: "once",
  mapping_remove: "once",
  mapping_set_range: "once",
  mapping_set_source: "once",
  // いくつものノートをまとめて。続けて動かすもの (notes_move) は、gesture.ts。
  notes_add: "once",
  notes_clear: "once",
  notes_copy: "once",
  notes_quantize: "once",
  notes_remove: "once",
  notes_stretch: "once",
  notes_velocity: "once",
  // ドラムのパッド: 足す・消す・名前・ノートと強さ・音は、どれも 1 回が 1 段 (値は、ほかの音作りの値と同じ `device_set_param`)。
  pad_add: "once",
  pad_remove: "once",
  pad_rename: "once",
  pad_set_keys: "once",
  pad_set_sample: "once",
  pad_set_chain: "once",
  pads_clear: "once",
  // いくつもの配置をまとめて。続けて動かすもの (placements_move) は、gesture.ts。
  placements_copy: "once",
  placements_remove: "once",
  // ラック。チェーンの音量だけは、続けて動かす (src/logic/gesture.ts)。
  rack_chain_add: "once",
  rack_chain_duplicate: "once",
  rack_chain_remove: "once",
  rack_chain_rename: "once",
  rack_chain_set_mute: "once",
  rack_group: "once",
  rack_move: "once",
  rack_remove: "once",
  rack_ungroup: "once",
  // シーンの並び。起動 (scene_launch) は、再生のコマンド。
  scene_add: "once",
  scene_clear_follow: "once",
  scene_duplicate: "once",
  scene_insert: "once",
  scene_move: "once",
  scene_remove: "once",
  scene_rename: "once",
  scene_set_follow: "once",
  // トラックの並び。
  track_duplicate: "once",
  track_move: "once",
} as const;
