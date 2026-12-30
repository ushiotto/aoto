// トラックの欄 (デバイスチェーンと、音の行き先) を撮る状態。一覧 (visual/shots.ts) に並ぶ。
import { LONG_SHOTS } from "./longShots";
import { RACK_SHOTS } from "./rackShots";
import type { Shot } from "./shots";
import { SONG_SHOTS } from "./songShots";

const BASS = { track: "Bass", device: "4 Filter" };
const LFO_SHOTS: Shot[] = [
  {
    name: "lfo",
    shows:
      "鳴っている Bass を 2 つの LFO が揺らしている: つまみに届くところの帯といまの値の印、段には形・速さ・種と、先ごとの量。バイパス中のデバイスの先は薄い",
    script: "lfo",
    clicks: ["Bass シーン2 Reese A"],
    chain: BASS,
    seen: { ".lfo-head button": 2 },
  },
  {
    name: "lfo-envelope",
    shows: "エンベロープが動かしている Cutoff を、LFO が揺らしている: 帯は、つまみの値ではなく、線の値のまわり",
    script: "lfo_envelope",
    clicks: ["Bass シーン2 Reese A"],
    chain: BASS,
    seen: { ".dial .driven": 1 },
  },
  {
    name: "lfo-mapping",
    shows: "LFO の先を、つまみを押して選んでいるところ: 選べるつまみに印。段は、終えるボタンのある 1 行だけになる",
    script: "lfo",
    clicks: ["Bass シーン2 Reese A"],
    chain: BASS,
    maps: "LFO 2 の先を、つまみを押して選ぶ",
    seen: { ".mixer .pickable": 2 },
  },
  {
    name: "lfo-full",
    shows: "LFO が上限の 8 つ、1 つめの先も上限の 8 つ。段の中だけがスクロールする",
    script: "lfo_full",
    chain: BASS,
    seen: { ".lfo-head button": 2 },
  },
  {
    name: "lfo-return",
    shows: "リターンの LFO。秒の速さなので、帯だけで、いまの値の印はない",
    script: "lfo_return",
    chain: { track: "Room", device: "1 Reverb" },
    seen: { ".device.open .swing-band": 1 },
  },
];

export const PANEL_SHOTS: Shot[] = [
  ...SONG_SHOTS,
  ...LFO_SHOTS,
  {
    name: "midi-learning",
    shows:
      "CLI が MIDI の割り当てを待っているのに、割り当ての面は開いていない: 下の帯が、部品を押すと先が替わることと、やめ方を言う",
    script: "demo",
    hears: "learning",
    seen: { ".recording-bar button": 1 },
  },
  {
    name: "chain",
    shows: "デバイスチェーンの欄: 短いチェーンで、サチュレーターを開いてある。遅れと、0 dB を超えたサンプルの数が出る",
    script: "chain_short",
    clicks: ["Drop"],
    chain: { track: "Kick", device: "7 Saturator" },
    seen: { ".device.open .dial": 3 },
  },
  {
    name: "chain-full",
    shows: "デバイスが上限の 16 個。一覧だけがスクロールする",
    script: "chain_full",
    chain: { track: "Kick", device: "2 Drive" },
  },
  ...RACK_SHOTS,
  ...LONG_SHOTS,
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
    name: "chain-chorus",
    shows: "4 声のコーラス",
    script: "chain_chorus",
    chain: { track: "Kick", device: "2 Chorus" },
  },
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
    name: "chain-analog",
    shows: "アナログの音源のつまみ: 2 つの波、サブと雑音、フィルターとその包絡、音量の包絡",
    script: "chain_analog",
    chain: { track: "Bass", device: "1 Source" },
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
    clicks: ["Drop"],
    routing: "Kick",
  },
  {
    name: "routing-buses",
    shows: "右の端: リターンとグループの見出しの違い、行き先の行、来る音の一覧 (グループの中身と、リターンの送り元)",
    script: "routing",
    clicks: ["Drop"],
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
  {
    name: "preferences-map",
    shows:
      "音声の設定の、MIDI の割り当ての面: 範囲と、同じつまみが動かすもののしるしが出る。長い一覧は、中でスクロールする",
    script: "mapped",
    preferences: { audio: "running", face: "Map", acts: [] },
  },
  {
    name: "preferences-map-learn",
    shows: "割り当てるあいだ: 選べる部品 (デバイスチェーンのつまみも) に印が付き、画面に部品のない操作は一覧から選ぶ",
    script: "mapped",
    chain: { track: "Bass", device: "4 Filter" },
    preferences: { audio: "running", face: "Map", learning: true, acts: [] },
    seen: { ".mapping-row:first-child": 1, ".mappings > button, .mappings > select": 2, ".device.open .dial": 2 },
  },
];
