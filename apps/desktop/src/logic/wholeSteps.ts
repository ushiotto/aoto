// 続けて動かすことのない操作の、ジェスチャーでの扱い (src/logic/gesture.ts の `STEPPED` の一部)。
/** どれも、1 回が 1 段。 */
export const WHOLE_STEPS = {
  // MIDI の割り当て。つまみを回して動かすほうの合言葉は、アプリが付ける (`midi:<番号>`: 画面の合言葉とは重ならない)。
  mapping_add: "once",
  mapping_set_source: "once",
  mapping_set_range: "once",
  mapping_remove: "once",
  // 曲の配置。画面はまだ送らない (src/cliOnly.ts)。
  arrange_add: "once",
  arrange_remove: "once",
  arrange_move: "once",
  arrange_trim: "once",
  arrange_split: "once",
  arrange_duplicate: "once",
  arrange_offset: "once",
  arrange_scene: "once",
  // ラック。画面はまだ送らない (src/cliOnly.ts)。音量を続けて動かす画面を足すときに、"steps" にする。
  rack_group: "once",
  rack_ungroup: "once",
  rack_remove: "once",
  rack_chain_add: "once",
  rack_chain_remove: "once",
  rack_chain_rename: "once",
  rack_chain_set_gain: "once",
  rack_chain_set_mute: "once",
  // いくつものノートをまとめて。続けて動かすもの (notes_move) は、gesture.ts。
  notes_clear: "once",
  notes_stretch: "once",
  notes_velocity: "once",
  notes_remove: "once",
  notes_copy: "once",
  notes_add: "once",
  notes_quantize: "once",
} as const;
