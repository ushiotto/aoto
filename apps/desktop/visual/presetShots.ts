// 利用者のディスクにあるものの欄 (プリセット、ライブラリのフォルダ、音を探す欄は soundShots.ts) を撮る状態。台本は visual/scripts/dialogs.ts (crates/aoto-harness/tests/gui_dialogs/presets.rs)。
import type { Shot } from "./shots";
import type { Press } from "./stage";
import { SOUND_SHOTS } from "./soundShots";

const CHAIN = ["Bass のデバイスチェーン", "Bass のチェーンのプリセット"];
const at = (
  script: NonNullable<Shot["dialogs"]>["script"],
  presses: Press[],
  shows: string | null = null,
): Pick<Shot, "script" | "dialogs"> => ({ script: "demo", dialogs: { script, presses, shows } });

export const PRESET_SHOTS: Shot[] = [
  ...SOUND_SHOTS,
  {
    name: "presets-chain",
    shows: "チェーンのプリセット: aoto のものを当てたところ。続けて別のものを押せる",
    ...at("presets", [...CHAIN, "aoto の Acid Saw を当てる"]),
    seen: { ".sample-search": 1, ".presets output": 1 },
  },
  {
    name: "presets-refused",
    shows:
      "マスターのプリセット: 音源のあるものは、見出し 1 つでうしろにまとまる。読めないものと新しい aoto のものは、理由と一緒に最後",
    ...at("presets", ["Master のデバイスチェーン", "Master のチェーンのプリセット"]),
  },
  {
    name: "presets-device",
    shows: "デバイス 1 つのプリセットを当てた。鍵が入っていないと言う",
    ...at("presets_device", [
      "Bass のデバイスチェーン",
      "Bass 6 Compressor",
      "Bass 6 Compressor のプリセット",
      "Duck を当てる",
    ]),
  },
  {
    name: "presets-into-rack",
    shows:
      "ラックのチェーンに、プリセットを足したところ。チェーンのプリセットは、見出し 1 つでうしろにまとまる。保存はない",
    ...at("presets_into", [
      "Bass のデバイスチェーン",
      "Bass ラック 1 チェーン 2 Dirt",
      { list: "Bass ラック 1 チェーン 2 Dirt にエフェクトを足す", option: "プリセット…" },
      "aoto の Wide Room を当てる",
    ]),
  },
  {
    name: "presets-racks",
    shows: "ラックのあるチェーンごと入れ替えたところ。ラックのあるプリセットは、いくつあるかを言う",
    ...at("presets_racks", [...CHAIN, { preset: "Parallel Dirt を当てる" }]),
  },
  {
    name: "presets-one-rack",
    shows: "ラック 1 つを、プリセットと入れ替えたところ。ラックではないものは、わけごとにうしろにまとまる",
    ...at("presets_one_rack", ["Bass のデバイスチェーン", "Bass ラック 1 のプリセット", "Dirt Rack を当てる"]),
  },
  {
    name: "presets-end",
    shows: "チェーンの末尾に、ラックのプリセットを足したところ。保存はない",
    ...at("presets_end", [
      "Bass のデバイスチェーン",
      { list: "デバイスを足す", option: "プリセット…" },
      "Dirt Rack を当てる",
    ]),
  },
  {
    name: "presets-save",
    shows: "いまのチェーンを保存する名前を打つ欄",
    ...at("presets", [...CHAIN, "保存…"]),
  },
  {
    name: "presets-kit",
    shows: "ドラムのチェーンを保存する名前を打つ欄: パッドの枚数と、名前がそのまま残ることを、保存する前に言う",
    ...at("presets_kit", ["Kit のデバイスチェーン", "Kit のチェーンのプリセット", "保存…"]),
  },
  {
    name: "presets-delete",
    shows: "プリセットを消す前に、名前をすべて見せて尋ねる",
    ...at(
      "presets",
      [
        ...CHAIN,
        { preset: "Reese for the second drop with a very long name that does not fit in one row (v12, darker) を消す" },
      ],
      "このプリセットを消しますか?",
    ),
  },
  {
    name: "presets-monitored",
    shows: "下にモニターの帯が出ているときの、プリセットを消す前の確認",
    ...at(
      "presets_monitored",
      [
        ...CHAIN,
        { preset: "Reese for the second drop with a very long name that does not fit in one row (v12, darker) を消す" },
      ],
      "このプリセットを消しますか?",
    ),
    hears: "deaf",
  },
  {
    name: "presets-unread",
    shows: "ライブラリを読めない: 理由と、することを言い、空には見せない",
    ...at("presets_unread", CHAIN),
  },
  {
    name: "preferences-library",
    shows: "音声の設定の、ライブラリのフォルダの面",
    ...at("presets", ["音声の設定", "Lib"]),
  },
  {
    name: "preferences-library-unread",
    shows: "ライブラリを読めないときの、フォルダの面: 別のフォルダを選べる",
    ...at("presets_unread", ["音声の設定", "Lib"]),
  },
];
