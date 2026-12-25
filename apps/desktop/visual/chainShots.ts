// 撮る画面のうち、デバイスチェーンの欄のもの。
import type { Shot } from "./shots";

export const CHAIN_SHOTS: Shot[] = [
  {
    name: "chain",
    shows: "デバイスチェーンの欄: 短いチェーンで、サチュレーターを開いてある。遅れと、0 dB を超えたサンプルの数が出る",
    script: "chain_short",
    clicks: ["Drop 3"],
    chain: { track: "Kick", device: "7 Saturator" },
  },
  {
    name: "chain-full",
    shows: "デバイスが上限の 16 個。一覧だけがスクロールする",
    script: "chain_full",
    chain: { track: "Kick", device: "2 Drive" },
  },
  {
    name: "chain-eq",
    shows: "EQ の 6 つのバンドをすべて使っている",
    script: "chain_eq",
    chain: { track: "Kick", device: "2 EQ" },
  },
  {
    name: "chain-delay",
    shows: "拍に合わせて左右を行き来するディレイ",
    script: "chain_delay",
    chain: { track: "Kick", device: "2 Delay" },
  },
  {
    name: "chain-reverb",
    shows: "リバーブ",
    script: "chain_reverb",
    chain: { track: "Kick", device: "2 Reverb" },
  },
  {
    name: "chain-bands-off",
    shows: "EQ のカットが切ってある (ハンドルが中抜き)",
    script: "chain_short",
    chain: { track: "Kick", device: "6 EQ" },
  },
  {
    name: "chain-bypassed",
    shows: "同じ EQ をバイパスしている (曲線が薄い破線)",
    script: "chain_bypassed",
    chain: { track: "Kick", device: "2 EQ" },
  },
];
