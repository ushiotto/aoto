// ラックのあるチェーンの欄を撮る状態。一覧 (visual/panelShots.ts) に並ぶ。
import type { Shot } from "./shots";

export const RACK_SHOTS: Shot[] = [
  {
    name: "chain-racks",
    shows:
      "ラックが 2 つ。はじめのものは 4 本: 開いているもの、ミュート中のもの、長い名前のもの、空のもの。2 つめは、まるごとバイパス中",
    script: "chain_racks",
    chain: { track: "Kick", device: "3 Drive" },
  },
  {
    name: "chain-racks-folded",
    shows: "上限の 4 つのラックに 4 本ずつ。どのチェーンもたたんである",
    script: "chain_racks_full",
    chain: { track: "Kick", device: "1 Source", folded: true },
  },
  {
    name: "chain-rack-naming",
    shows: "開いているチェーンの名前を書き換えている",
    script: "chain_racks",
    chain: { track: "Kick", device: "3 Drive", press: "Kick ラック 1 チェーン 1 Clean の名前を変える" },
  },
  {
    name: "chain-rack-asking",
    shows: "2 つめのラックを消してよいかの確認。ラックの外のエフェクトには「Rack」",
    script: "chain_racks",
    chain: { track: "Kick", device: "2 EQ", press: "Kick ラック 2 を消す" },
  },
  {
    name: "chain-rack-dropping",
    shows: "ラックの外の EQ を、たたんであるチェーンの上まで運んでいる。離すと、そのいちばんうしろに入る",
    script: "chain_racks",
    chain: {
      track: "Kick",
      device: "3 Drive",
      holds: { device: "Kick 2 EQ", over: "Kick ラック 1 チェーン 4 (名前なし)" },
    },
  },
  {
    name: "chain-rack-carrying",
    shows: "2 つめのラックを、はじめのラックの上まで運んでいる。離すと、その前に入る。中のチェーンは、行き先にならない",
    script: "chain_racks",
    chain: {
      track: "Kick",
      device: "1 Source",
      holds: { device: "Kick ラック 2", over: "Kick ラック 1 チェーン 1 Clean" },
    },
  },
  {
    name: "chain-rack-refusing",
    shows: "鍵のあるコンプレッサーを掴んでいる。ラックの見出しが、入れられないわけを言う",
    script: "chain_racks_refusing",
    chain: {
      track: "Kick",
      device: "1 Source",
      holds: { device: "Kick 8 Compressor", over: "Kick ラック 1 チェーン 4 (名前なし)" },
    },
  },
  {
    name: "chain-rack-macros",
    shows:
      "ラックの下に、マクロが 3 つ。はじめのものの設定を開いて、名前と、回す先 3 つの範囲と、ずれている先の印が見える",
    script: "chain_rack_macros",
    chain: { track: "Kick", device: "1 Source", folded: true, press: "Kick ラック 1 マクロ 1 Push の設定" },
  },
  {
    name: "chain-rack-macros-mapping",
    shows: "マクロの先を、つまみを押して選んでいるところ: 選べるつまみに印。もう回しているつまみに、マクロの名前",
    script: "chain_rack_macros",
    chain: {
      track: "Kick",
      device: "3 Drive",
      press: ["Kick ラック 1 マクロ 1 Push の設定", "Kick ラック 1 マクロ 1 Push の先を、つまみを押して選ぶ"],
    },
  },
  {
    name: "chain-rack-macros-full",
    shows: "上限の 8 つのマクロ。チェーンをすべてたたんでも、残る",
    script: "chain_rack_macros_full",
    chain: { track: "Kick", device: "1 Source", folded: true },
  },
  {
    name: "chain-rack-macros-dropped",
    shows: "先のあったデバイスを消したところ。下の帯に、失った先のことわり",
    script: "chain_rack_macros_dropped",
    chain: { track: "Kick", device: "1 Source", folded: true },
  },
  {
    name: "chain-rack-copied",
    shows: "チェーンを複製したところ: 写しはミュート中。下の帯に、もとのチェーンに残した線と LFO のことわり",
    script: "chain_rack_copied",
    chain: { track: "Kick", device: "1 Source", folded: true, press: "Kick ラック 1 チェーン 2 Dirt" },
  },
  {
    name: "chain-racks-master",
    shows: "マスターの、並列のコンプレッサーのラックと、そのマクロ。うしろにリミッター",
    script: "chain_racks_master",
    chain: { track: "Master", device: "1 EQ" },
  },
];
