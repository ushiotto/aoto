// 録音の画面を撮る状態: 段階と結果の 1 つずつ、テイクの一覧、入力の設定、パンチの範囲。台本は visual/scripts/dialogs.ts と audio.ts。
import type { Shot } from "./shots";

/** 録音先: 右の端に足したオーディオトラックの、いちばん下の空のスロット。 */
const SLOT = { right: 6, down: 6 };
/** 足した音源のトラックの、いちばん上のクリップ。 */
const PULSE = { right: 6, down: 0 };
const LIST = "録ったテイク";
const at = (
  script: NonNullable<Shot["dialogs"]>["script"],
  ...presses: string[]
): Pick<Shot, "script" | "dialogs"> => ({
  script: "demo",
  dialogs: { script, presses, slot: SLOT, shows: null },
});

/** 曲の画面で撮る、演奏の台本。 */
const performed = (script: NonNullable<Shot["dialogs"]>["script"]): Pick<Shot, "script" | "dialogs"> => ({
  script: "demo",
  dialogs: { script, presses: ["Song"], shows: null },
});

export const RECORDING_SHOTS: Shot[] = [
  { name: "record-ready", shows: "録音の対象にしたトラックの空のスロット: 録音を始めるボタン", ...at("record_ready") },
  { name: "record-opening", shows: "入力を開いている。macOS の許可を求めることがあると言う", ...at("record_opening") },
  { name: "record-waiting", shows: "入力が開き、再生を待っている。入力のメーターが出る", ...at("record_waiting") },
  { name: "record-live", shows: "録っている: 長さ、入力のメーター、スロットのしるし", ...at("record_live") },
  {
    name: "record-finishing",
    shows: "録り終えて、残りを書いている。もう終えるボタンは押せない",
    ...at("record_finishing"),
  },
  {
    name: "record-publishing",
    shows: "クリップにしている。長さは録り終えたときのまま、仕事の進みが出る",
    ...at("record_publishing"),
  },
  {
    name: "record-placed",
    shows: "録った音がクリップになった",
    script: "demo",
    scrolled: true,
    dialogs: { script: "record_placed", presses: [], shows: null },
  },
  {
    name: "record-opened",
    shows: "録ったばかりのクリップを開いた: 範囲は音の頭から終わりまでで、両端のつまみが波形の枠の中に収まる",
    script: "demo",
    dialogs: { script: "record_placed", presses: [], slot: SLOT, shows: null },
  },
  { name: "record-refused", shows: "マイクを使えなかった。どこで許可するかを言う", ...at("record_refused") },
  { name: "record-kept", shows: "テイクのまま残った: 理由、欠け、無音、取りこぼし", ...at("takes") },
  {
    name: "notes-ready",
    shows: "録音の対象にした音源のトラックの空のスロット: 弾いて録るボタンと、寄せる格子",
    ...at("notes_ready"),
  },
  {
    name: "notes-clip",
    shows: "ノートのクリップを開いた: 重ねて録るボタンが、上の帯に収まる",
    ...at("notes_ready"),
    dialogs: { script: "notes_ready", presses: [], slot: PULSE, shows: null },
  },
  { name: "notes-waiting", shows: "重ねるクリップに録り始めた: 再生を待っている", ...at("notes_waiting") },
  { name: "notes-live", shows: "空のスロットに弾いている: 数と、スロットのしるし", ...at("notes_live") },
  {
    name: "notes-over",
    shows: "開いているクリップに重ねて弾いている。もう 1 度始めるボタンは押せない",
    ...at("notes_over"),
    dialogs: { script: "notes_over", presses: [], slot: PULSE, shows: null },
  },
  { name: "notes-laid", shows: "弾いた音がクリップになった。いくつ、どこに置いたかを言う", ...at("notes_laid") },
  {
    name: "notes-troubled",
    shows: "頼んだスロットが埋まっていたので、次の空きに置いた。音にならなかった鍵と、入らないベンドのことも言う",
    ...at("notes_troubled"),
  },
  {
    name: "monitor-off",
    shows: "入力を聞くことにしてある曲を開いたところ: まだ聞いていない。ハウリングのことを言う",
    ...at("monitor"),
  },
  {
    name: "monitor-on",
    shows: "入力を聞いている: 遅れが出る",
    ...at("monitor"),
    hears: "monitoring",
  },
  {
    name: "monitor-failed",
    shows: "聞いている途中で、入力デバイスがいなくなった。することを言う",
    ...at("monitor"),
    hears: "deaf",
  },
  {
    name: "takes",
    shows: "テイクの一覧: 選んである空のスロットに入れるか、捨てる。読めないテイクもある",
    script: "demo",
    dialogs: { script: "takes", presses: [`${LIST}の一覧`], slot: SLOT, shows: LIST },
  },
  {
    name: "takes-laps",
    shows: "ループしながら録ったテイクを開いて、どの周をクリップにするかを選ぶ",
    script: "demo",
    dialogs: {
      script: "takes_laps",
      presses: [`${LIST}の一覧`, "2026-12-24 21:30:00 · Voice › Verse の周"],
      slot: SLOT,
      shows: LIST,
    },
  },
  {
    name: "takes-discard",
    shows: "テイクを捨てる前に、名前・時刻・長さを見せて尋ねる",
    script: "demo",
    dialogs: {
      script: "takes",
      presses: [`${LIST}の一覧`, "2026-12-24 22:30:00 · Voice › Verse を捨てる"],
      slot: SLOT,
      shows: "このテイクを捨てますか?",
    },
  },
  {
    name: "preferences-input",
    shows: "録音に使う入力の設定。4 チャンネルの入力から既定のマイクに替えた: 無いチャンネルは 1 に戻る",
    script: "demo",
    preferences: {
      audio: "input",
      face: "Input",
      acts: [{ select: "入力デバイス", option: "既定 (BUILT-IN MICROPHONE)" }],
    },
  },
  {
    name: "perform-waiting",
    shows: "演奏を曲に録るボタンを押し、曲が動き出すのを待っている",
    ...performed("perform_waiting"),
  },
  {
    name: "perform-punch",
    shows: "パンチを入れて演奏を録っている。範囲に着く前から、どこが録られるかを言う",
    ...performed("perform_punch"),
  },
  {
    name: "perform-live",
    shows: "演奏を曲に録っている: ループの 2 周め。起動したクリップは枠、止めたトラックは斜線、下の配置は隠れる",
    ...performed("perform_live"),
  },
  {
    name: "perform-laid",
    shows: "演奏を曲に並べた。曲を止めたので終わったことと、消えたクリップを写しから置いたことを言う",
    ...performed("perform_laid"),
  },
  {
    name: "perform-knobs",
    shows: "演奏のつまみの動きも曲に書いた。書けなかった値の名前と、クリップに書くにはどうするかを言う",
    ...performed("perform_knobs"),
  },
  {
    name: "perform-failed",
    shows: "演奏を曲に並べられなかった。理由を言う",
    ...performed("perform_failed"),
  },
  {
    name: "punch",
    shows: "パンチの範囲の欄 (メトロノームと起動の設定の場所に開く)",
    script: "transport",
    opens: "パンチの範囲",
  },
];
