// シンセの音源を開いた欄を撮る状態。
import type { Shot } from "./shots";

export const SYNTH_SHOTS: Shot[] = [
  {
    name: "chain-fm",
    shows: "FM の音源のつまみ: 比と深さ、深さの包絡、音量の包絡",
    script: "chain_fm",
    chain: { track: "Bass", device: "1 Source" },
  },
  {
    name: "chain-wavetable",
    shows: "ウェーブテーブルの音源: いまの位置とワープの波形 1 周期、表、位置とその包絡、ワープ",
    script: "chain_wavetable",
    chain: { track: "Bass", device: "1 Source" },
  },
  {
    name: "chain-wavetable-own",
    shows: "音声ファイルから作った表: 名前と波形の数、選ぶボタン、いまの位置の波形 1 周期",
    script: "demo",
    dialogs: { script: "own_table", presses: ["Teeth のデバイスチェーン", "Teeth 1 Source"], shows: null },
    seen: { ".chain .wave-plot": 1, "[data-operation=table_open]": 1 },
  },
  {
    name: "chain-analog",
    shows: "アナログの音源のつまみ: 2 つの波、サブと雑音、フィルターとその包絡、音量の包絡",
    script: "chain_analog",
    chain: { track: "Bass", device: "1 Source" },
  },
];
