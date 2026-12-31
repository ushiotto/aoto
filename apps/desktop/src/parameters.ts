// Rust から生成された値の表 (src/bindings/PARAMETERS.ts など) の唯一の入口。範囲・単位・既定値・選べる値・デバイスの名前と遅れとチェーンの中の部分・スケールの音・ループのつなぎ方を分ける長さ・ワープのもとのテンポの範囲・伸び縮みさせるループの重ね方・波形の絵の点の数の上限・ノートをそろえる格子・ラックとチェーンの数の上限・パッドの数の上限・まとめて取り込むファイルの数の上限・バウンスの上限・音から切る表の 1 周期の範囲・曲の限り・断られた理由の文に入れる上限・クリップの長さの上限・ウェーブテーブルの絵・Command の表 (CLI の引数の順、再生のもの、続けるとまとまるもの) は、ここからだけ読む。
// 再生成: scripts/gen-types.sh
export { CHAIN_PARTS } from "./bindings/CHAIN_PARTS";
export { CLIP_LIMIT } from "./bindings/CLIP_LIMIT";
export { CLI_ORDER, MERGES, PLAYBACK } from "./bindings/COMMANDS";
export { KIND_NAMES } from "./bindings/DEVICES";
export { LATENCY_FRAMES } from "./bindings/LATENCY_FRAMES";
export { CHOICES, CLIP_PARAMETERS, MIX_PARAMETERS, PARAMETERS } from "./bindings/PARAMETERS";
export { IMPORT_LIMITS } from "./bindings/IMPORT_LIMITS";
export { OUTLINE_LIMIT } from "./bindings/OUTLINE_LIMIT";
export { PAD_LIMITS } from "./bindings/PAD_LIMITS";
export { QUANTIZE_GRIDS } from "./bindings/QUANTIZE_GRIDS";
export { BOUNCE_LIMITS } from "./bindings/BOUNCE_LIMITS";
export { TABLE_CUT_LIMITS } from "./bindings/TABLE_CUT_LIMITS";
export { RACK_LIMITS } from "./bindings/RACK_LIMITS";
export { SAMPLE_JOIN } from "./bindings/SAMPLE_JOIN";
export { SCALES } from "./bindings/SCALES";
export { WARP_JOIN } from "./bindings/WARP_JOIN";
export { LIMITS } from "./bindings/LIMITS";
export { MIN_PLACEMENT } from "./bindings/MIN_PLACEMENT";
export { SONG_LIMIT } from "./bindings/SONG_LIMIT";
export { WARP_TEMPOS } from "./bindings/WARP_TEMPOS";
export { WAVE_CYCLE, WAVE_LEVELS, WAVE_MOST, WAVE_NARROWEST, WAVE_SHAPES } from "./bindings/WAVE_SHAPES";
