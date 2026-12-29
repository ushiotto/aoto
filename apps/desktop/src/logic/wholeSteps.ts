// 続けて動かすことのない操作の、ジェスチャーでの扱い (src/logic/gesture.ts の `STEPPED` の一部)。
/** どれも、1 回が 1 段。 */
export const WHOLE_STEPS = {
  // 曲の配置。
  arrange_add: "once",
  arrange_duplicate: "once",
  arrange_move: "once",
  arrange_offset: "once",
  arrange_remove: "once",
  arrange_scene: "once",
  arrange_split: "once",
  arrange_trim: "once",
  // ラックのマクロ。画面はまだ送らない (src/cliOnly.ts)。回すのだけは、続けて動かす (src/logic/gesture.ts)。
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
  // いくつもの配置をまとめて。
  placements_copy: "once",
  placements_move: "once",
  placements_remove: "once",
  // ラック。チェーンの音量だけは、続けて動かす (src/logic/gesture.ts)。
  rack_chain_add: "once",
  rack_chain_remove: "once",
  rack_chain_rename: "once",
  rack_chain_set_mute: "once",
  rack_group: "once",
  rack_remove: "once",
  rack_ungroup: "once",
} as const;
