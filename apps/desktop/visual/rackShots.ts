// ラックのあるチェーンの欄を撮る状態。一覧 (visual/panelShots.ts) に並ぶ。
import type { Shot } from "./shots";

export const RACK_SHOTS: Shot[] = [
  {
    name: "chain-racks",
    shows: "ラックが 2 つ。はじめのものは 4 本: 開いているもの、ミュート中のもの、長い名前のもの、空のもの",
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
    name: "chain-racks-master",
    shows: "マスターの、並列のコンプレッサーのラック。うしろにリミッター",
    script: "chain_racks_master",
    chain: { track: "Master", device: "1 EQ" },
  },
];
