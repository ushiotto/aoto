// 音を探す欄を撮る状態。台本は visual/scripts/dialogs.ts (crates/aoto-harness/tests/gui_dialogs/sounds.rs)。
import type { Shot } from "./shots";

const OPEN = ["音を探す"];
const at = (
  script: NonNullable<Shot["dialogs"]>["script"],
  presses: string[] = OPEN,
  types?: string,
): Pick<Shot, "script" | "dialogs"> => ({
  script: "demo",
  dialogs: { script, presses, shows: null, ...(types !== undefined && { types }) },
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
  { name: "sounds-found", shows: "言葉で絞った一覧", ...at("sounds", OPEN, "kick") },
  { name: "sounds-nothing", shows: "その言葉を含む音がない", ...at("sounds_nothing", OPEN, "zzz") },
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
  { name: "sounds-waiting", shows: "取り込みが終わるのを待ってから、探す", ...at("sounds_waiting") },
  { name: "sounds-unread", shows: "フォルダの一覧を読めない: 理由を言い、空には見せない", ...at("sounds_unread") },
];
