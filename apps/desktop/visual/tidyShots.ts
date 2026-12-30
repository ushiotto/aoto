// 音声ファイルの片づけを撮る状態。台本は crates/aoto-harness/tests/gui_dialogs/tidying.rs (画面の時計も、台本が決める)。
import type { Shot } from "./shots";

/** 音声ファイルの一覧を開いて、使われていないファイルを調べるまで。 */
export const LOOKING = [
  "Break のデバイスチェーン",
  "Break 1 Source",
  "音を選ぶ…",
  "一覧…",
  "使われていないファイルを調べる",
];

const tidying = (name: string, shows: string, script: "tidying" | "tidying_due", ...then: string[]): Shot => ({
  name,
  shows,
  script: "demo",
  dialogs: { script, presses: [...LOOKING, ...then], shows: "音声ファイル" },
});

export const TIDY_SHOTS: Shot[] = [
  tidying("assets-unused", "音声ファイルの片づけ: 使われていないファイルの数と大きさと、隔離するボタン", "tidying"),
  tidying(
    "assets-put-away",
    "隔離したあと: したことと、隔離にあるもの、戻すボタンと、あと何日か",
    "tidying",
    "隔離する",
  ),
  tidying(
    "assets-due",
    "期限の来た隔離があるとき: 消えて戻せないものの数と大きさを、先に尋ねる",
    "tidying_due",
    "隔離する",
  ),
  {
    name: "assets-behind",
    shows: "保存が写せなかった音声ファイルの帯: 数と理由と、残っている場所、集めるボタン",
    script: "demo",
    dialogs: { script: "left_behind", presses: ["Save As"], shows: null },
    seen: { ".export-news [data-operation=asset_collect]": 1 },
  },
];
