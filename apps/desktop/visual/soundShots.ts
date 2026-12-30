// 音を探す欄を撮る状態。台本は visual/scripts/dialogs.ts (crates/aoto-harness/tests/gui_dialogs/sounds.rs)。
import type { Shot } from "./shots";
import type { Press } from "./stage";

const OPEN = ["音を探す"];
const at = (
  script: NonNullable<Shot["dialogs"]>["script"],
  presses: Press[] = OPEN,
  types?: string,
  sound?: NonNullable<Shot["dialogs"]>["sound"],
): Pick<Shot, "script" | "dialogs"> => ({
  script: "demo",
  dialogs: { script, presses, shows: null, ...(types !== undefined && { types }), ...(sound && { sound }) },
});

export const SOUND_SHOTS: Shot[] = [
  { name: "sounds-no-folder", shows: "音を探す欄: 見るフォルダが 1 つもない", ...at("sounds_first") },
  {
    name: "sounds-added",
    shows: "フォルダを足したところ: まだ調べていない。フォーカスは「いま調べる」にある",
    ...at("sounds_first", [...OPEN, "フォルダを足す…"]),
  },
  {
    name: "sounds",
    shows:
      "調べた音の一覧: 同じ名前はフォルダで、長い名前は終わりの番号で見分けられる。壊れた音は、理由と一緒に淡く出る",
    ...at("sounds"),
    seen: { ".sample-search": 1, ".sound-row": 4 },
  },
  {
    name: "sounds-chosen",
    shows:
      "選んだ音: 取り込まずに読んだ波形と、鳴らすボタンと大きさ、行き先の名前の出ているボタン。一覧は縮むが、行は残る",
    ...at("sounds_imported", OPEN, undefined, { name: "Amen", presses: [] }),
    seen: { ".found-wave": 1, "[data-operation=sound_import]": 3 },
  },
  {
    name: "sounds-heard",
    shows: "選んだ音を、取り込まずに鳴らしている: ボタンは止めるものに替わり、名前の横にピークが出る",
    ...at("sounds_imported", OPEN, undefined, { name: "Amen", presses: [] }),
    hears: "heard",
    seen: { "[data-operation=sound_stop]": 1, ".found-head output": 1 },
  },
  {
    name: "sounds-too-loud",
    shows: "選んだ音が 0 dB を超えるので、手前で止めた: 名前の横にピーク、大きさの下にわけが出る",
    ...at("sounds_imported", OPEN, undefined, { name: "Amen", presses: [] }),
    hears: "too_loud",
    seen: { "[data-operation=sound_play]": 1, ".found-sound p.error": 1 },
  },
  {
    name: "sounds-imported",
    shows: "新しいトラックに取り込んだところ: 入ったスロットまで送られ、選んだ音と一覧はそのまま残る",
    ...at("sounds_imported", OPEN, undefined, { name: "Amen", presses: ["新しいトラック › シーン 1"] }),
  },
  {
    name: "sounds-sliced",
    shows:
      "見つけた音を、取り込みながら切り分けたところ: できたドラムのトラックが選ばれ、何枚になったかが出る。選んだ音はそのまま残る",
    ...at("sounds_sliced", OPEN, undefined, { name: "Amen", presses: ["切り分ける › シーン 1"] }),
    seen: { ".found-sound output": 1 },
  },
  {
    name: "sounds-carried",
    shows: "見つけた音を、オーディオトラックの空のスロットの上まで運んでいる: 行き先に名前が出る",
    ...at("sounds_imported", OPEN, undefined, { name: "Amen", presses: ["新しいトラック › シーン 1"] }),
    carries: { from: { sound: "Snare" }, to: "Amen シーン2 空" },
  },
  {
    name: "sounds-no-wave",
    shows: "選んだ音のファイルがなくなっていた: 波形の場所に、理由と、もう 1 度読むボタン。取り込むボタンは押せない",
    ...at("sounds_no_wave", OPEN, undefined, { name: "Amen", presses: [] }),
  },
  { name: "sounds-found", shows: "言葉で絞った一覧", ...at("sounds", OPEN, "kick") },
  { name: "sounds-nothing", shows: "その言葉を含む音がない", ...at("sounds_nothing", OPEN, "zzz") },
  {
    name: "sounds-narrowed",
    shows: "長さで絞った一覧: 絞っている項目は色が替わり、やめるボタンが並ぶ",
    ...at("sounds_narrowed", [...OPEN, { list: "長さで絞る", option: "1 秒まで" }]),
    seen: { ".sound-filters button": 1, ".sound-row": 3 },
  },
  { name: "sounds-empty", shows: "調べたフォルダに、音が 1 つもない", ...at("sounds_empty") },
  {
    name: "sounds-missing",
    shows: "フォルダの 1 つを読めない (外したディスクなど): 前に調べた音は、淡く残る",
    ...at("sounds_missing"),
  },
  { name: "sounds-scanning", shows: "前の一覧を見せたまま、調べ直している", ...at("sounds_scanning") },
  {
    name: "sounds-scanning-closed",
    shows: "欄を閉じていても、調べている仕事は、下の帯からやめられる",
    ...at("sounds_scanning", []),
  },
  {
    name: "sounds-two-jobs",
    shows: "調べることと取り込みが並んで進む: 下の帯から、どちらもやめられる",
    ...at("sounds_two_jobs", []),
  },
  { name: "sounds-unread", shows: "フォルダの一覧を読めない: 理由を言い、空には見せない", ...at("sounds_unread") },
];
