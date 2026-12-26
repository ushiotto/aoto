// トラックの欄 (デバイスチェーンと、音の行き先) を撮る状態。一覧 (visual/shots.ts) に並ぶ。
import type { Shot } from "./shots";

export const PANEL_SHOTS: Shot[] = [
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
    name: "chain-compressor",
    shows:
      "別のトラックを鍵にして下げているコンプレッサーと、天井に当たっているリミッター。どちらにも、下げている量が出る",
    script: "chain_compressor",
    chain: { track: "Kick", device: "2 Compressor" },
  },
  {
    name: "chain-notes",
    shows: "音源の前のスケール・コード・アルペジエーター。スケールの中の鍵と、コードが足す音がいつも読める",
    script: "chain_notes",
    chain: { track: "Bass", device: "2 Chord" },
  },
  {
    name: "chain-arpeggiator",
    shows: "アルペジエーターのつまみ",
    script: "chain_notes",
    chain: { track: "Bass", device: "3 Arpeggiator" },
  },
  {
    name: "chain-master",
    shows: "マスターのデバイスチェーン: Kick を鍵にしたコンプレッサーと、最後のリミッター。行き先の面はない",
    script: "chain_master",
    chain: { track: "Master", device: "2 Limiter" },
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
  {
    name: "routing",
    shows: "グループ (入れ子) とリターンにつないで鳴っている。Kick の行き先 (出力とセンド) を開いてある",
    script: "routing",
    clicks: ["Drop 3"],
    routing: "Kick",
  },
  {
    name: "routing-buses",
    shows: "右の端: リターンとグループの見出しの違い、行き先の行、来る音の一覧 (グループの中身と、リターンの送り元)",
    script: "routing",
    clicks: ["Drop 3"],
    scrolled: true,
  },
  {
    name: "routing-return",
    shows: "リターンの行き先: 出力はマスターだけ (グループは理由つきで選べない)、リターンから別のリターンへ送っている",
    script: "routing",
    routing: "Room",
  },
  {
    name: "routing-full",
    shows: "上限いっぱいの 64 本。8 段の入れ子のいちばん内側のトラックから、12 のリターンのすべてへ送っている",
    script: "routing_full",
    routing: "Kick",
  },
  {
    name: "routing-full-scrolled",
    shows: "同じ 64 本を右の端までスクロールした: リターンに、送り元が 63 本まで並ぶ",
    script: "routing_full",
    scrolled: true,
  },
];
