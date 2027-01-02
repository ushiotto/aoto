// シンセの音源を開いた欄を撮る状態。
import type { Shot } from "./shots";

export const SYNTH_SHOTS: Shot[] = [
  {
    name: "chain-fm",
    shows:
      "FM の音源のつまみ: 比と深さ、深さの包絡、音量の包絡。深さは、ノートごとの LFO が揺らしていて、帯だけで印はない",
    script: "chain_fm",
    chain: { track: "Bass", device: "1 Source" },
    seen: { ".device.open .swing-band": 1, ".lfo-start": 1 },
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
    name: "chain-wavetable-cut",
    shows: "音から表を切る欄: 切り方と、波形の上の切るところの印 (雑音のところは短い)、範囲の両端のつまみ",
    script: "demo",
    dialogs: {
      script: "cut_table",
      presses: [
        "Growl のデバイスチェーン",
        "Growl 1 Source",
        "音から切る…",
        "growl (one take).wav 1 s · 48 kHz · モノラル",
      ],
      shows: null,
    },
    seen: { ".cut-wave .cut-unpitched[d^=M]": 1, ".cut-wave [role=slider]": 2 },
  },
  {
    name: "chain-analog",
    shows: "アナログの音源のつまみ: 2 つの波、サブと雑音、フィルターとその包絡、音量の包絡",
    script: "chain_analog",
    chain: { track: "Bass", device: "1 Source" },
  },
];
