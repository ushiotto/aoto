// 音の書き出しと、トラックのバウンスを撮る状態。一覧 (visual/shots.ts) に並ぶ。台本は visual/scripts/dialogs.ts。
import type { Shot } from "./shots";

const PANEL = ["Bass のデバイスチェーン", "行き先の面", "Bass をバウンスする"];
const SONG_PANEL = ["Bass の欄 (デバイスチェーンと行き先)", "行き先の面", "Bass をバウンスする"];

export const EXPORT_SHOTS: Shot[] = [
  {
    name: "export-dialog",
    shows: "音を書き出すダイアログ: 曲の、ループの範囲を、鳴り終わるまで",
    script: "demo",
    dialogs: {
      script: "exports",
      presses: ["Song", "音を書き出す", { list: "余韻", option: "鳴り終わるまで" }, "ループの範囲"],
      shows: "音を書き出す",
    },
  },
  {
    name: "export-done",
    shows: "24 bit で書き出した。結果の帯に、割れたことと、終わりが切れていることが出る",
    script: "demo",
    dialogs: {
      script: "exports",
      presses: ["音を書き出す", { list: "形式", option: "24 bit" }, "書き出す…"],
      shows: null,
    },
  },
  {
    name: "export-stems",
    shows: "すべて選んだところ: 16 bit のディザー、そろえる大きさ 3 つ、トラックごとのファイル",
    script: "demo",
    dialogs: {
      script: "exports_stems",
      presses: [
        "音を書き出す",
        { list: "形式", option: "16 bit" },
        "ディザー",
        "ピーク",
        "True Peak",
        "LUFS",
        "トラックごとにも分ける",
      ],
      shows: "音を書き出す",
    },
  },
  {
    name: "export-stems-done",
    shows: "24 bit のステムを書き出した。割れたステムと、終わりが切れたステムの名前が出る",
    script: "demo",
    dialogs: {
      script: "exports_stems",
      presses: ["音を書き出す", { list: "形式", option: "24 bit" }, "トラックごとにも分ける", "書き出す…"],
      shows: null,
    },
  },
  {
    name: "bounce-dialog",
    shows: "トラックをバウンスするダイアログ: クリップの、4 周めだけを、もとを消して書く",
    script: "demo",
    dialogs: {
      script: "bounces",
      presses: [...PANEL, "最後の 1 周だけ", "もとのトラックを消す"],
      shows: "Bass をバウンス",
    },
  },
  {
    name: "bounce-dialog-song",
    shows: "曲の画面から: 曲の配置すべてを、もとを残して書く",
    script: "demo",
    dialogs: { script: "bounces", presses: ["Song", ...SONG_PANEL], shows: "Bass をバウンス" },
  },
  {
    name: "bounce-done",
    shows: "バウンスの結果の帯: できたトラックと長さとピーク、割れたこと、一緒になくしたもの、「見る」",
    script: "demo",
    dialogs: {
      script: "bounces",
      presses: [...PANEL, "最後の 1 周だけ", "もとのトラックを消す", "バウンス"],
      shows: null,
    },
  },
];
