// 最小の窓で、何をいくつ開いても、どの部品も、見えているか、スクロールすれば見えること。足りない高さは、どれかが譲る (src/styles/frame.css)。
// 開けるものの組み合わせは数千になるので、どの 3 つの組も 1 度は一緒に開くように選んだ、少しの状態だけを回る。画像は撮らない。
// 欄を足したら、下の表に 1 行足す。ダイアログは、visual/tour.spec.ts が 1 つずつ、この大きさで確かめる。
import { expect, test, type Page } from "@playwright/test";
import type { Job, KnobLeftOutReason } from "../src/types";
import { open, pressAll, type Options } from "./app";
import { cover } from "./cover";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { DIALOG_SCRIPTS } from "./scripts/dialogs";
import { SCRIPTS } from "./scripts/index";
import type { Script, Stage } from "./stage";

/** 押すだけで、スクロールはしない: 隠れているボタンでも押せて、そのあとの検査が、隠れていることを言う。 */
const press = (page: Page, name: string | RegExp) =>
  page.getByRole("button", { name, exact: true }).first().dispatchEvent("click");

async function type(page: Page, ...keys: string[]) {
  await page.getByRole("main").focus();
  for (const key of keys) await page.keyboard.press(key);
}
const times = (count: number, key: string) => Array.from({ length: count }, () => key);

type Opening = (page: Page) => Promise<unknown>;
const nothing: Opening = () => Promise.resolve();

const PROJECTS: Record<string, { script: Script; options?: Options }> = {
  // 左上がノートのクリップで、7 列めが音声ファイルのトラック。
  clips: { script: SCRIPTS.demo, options: { dialogs: "clips" } },
  // 見出しの下に、行き先の行が出る。
  routing: { script: SCRIPTS.routing },
  // 曲に、配置と、拍子の変わるところがある。
  song: { script: SCRIPTS.song_long },
};

const EXPORT: Job = {
  id: "00000000000000c1.1",
  kind: "export",
  state: "running",
  done_bytes: 1_000_000_000,
  total_bytes: 2_000_000_000,
};
const { take } = DIALOG_SCRIPTS.takes_monitored.start;
const { song_recorded: performed } = DIALOG_SCRIPTS.perform_knobs.start;
const REASONS: readonly KnobLeftOutReason[] = [
  "clip_line",
  "not_automatable",
  "too_many_lines",
  "too_many_points",
  "document_full",
  "gone",
  "outside_punch",
];
/** 曲に書けなかったつまみの、わけがどれも出ている: 知らせが何行にもなる。 */
const LEFT_OUT = REASONS.flatMap((reason) => performed.knobs_left_out.map((knob) => ({ ...knob, reason })));
/** 下の帯の上に並ぶ知らせ。 */
const NEWS: Record<string, { view: Partial<Stage["view"]>; count: number }> = {
  none: { view: {}, count: 0 },
  take: { view: { take }, count: 1 },
  all: {
    view: {
      take,
      note_recorded: DIALOG_SCRIPTS.notes_troubled.start.note_recorded,
      song_recorded: { ...performed, knobs_left_out: LEFT_OUT },
      export: EXPORT,
    },
    count: 4,
  },
};

const note: Opening = (page) => type(page, "ArrowRight");
const song: Opening = (page) => press(page, "Song");
/** 下の欄。`on` は、それを開けるプロジェクト。 */
const LOWER: Record<string, { on: readonly string[]; show: Opening }> = {
  none: { on: ["clips", "routing"], show: nothing },
  note: { on: ["clips", "routing"], show: note },
  "note+follow": {
    on: ["clips", "routing"],
    show: async (page) => {
      await note(page);
      await press(page, "フォローアクション");
    },
  },
  "note+quantize": {
    on: ["clips", "routing"],
    show: async (page) => {
      await note(page);
      await press(page, "ノートをそろえる");
    },
  },
  "note+lane": {
    on: ["clips", "routing"],
    show: async (page) => {
      await note(page);
      await page.getByRole("combobox", { name: "エンベロープ" }).selectOption({ index: 1 });
    },
  },
  audio: { on: ["clips"], show: (page) => type(page, ...times(7, "ArrowRight")) },
  blank: {
    on: ["clips", "routing"],
    show: async (page) => {
      await type(page, "ArrowRight", ...times(3, "ArrowDown"));
      await expect(page.locator(".roll [data-operation=midi_file_open]")).toHaveCount(1);
    },
  },
  empty: { on: ["clips"], show: (page) => type(page, ...times(7, "ArrowRight"), ...times(6, "ArrowDown")) },
  song: { on: ["clips", "song"], show: song },
  "song+clip": {
    on: ["song"],
    show: async (page) => {
      await song(page);
      await type(page, "ArrowDown", "ArrowRight");
      await expect(page.locator(".song-chosen")).toHaveCount(1);
    },
  },
  "song+line": {
    on: ["clips", "song"],
    show: async (page) => {
      await song(page);
      await type(page, "a");
      await expect(page.locator(".song-line")).toBeVisible();
    },
  },
  "song+flag+line": {
    on: ["song"],
    show: async (page) => {
      await song(page);
      await type(page, "+", "PageUp", "a");
      await press(page, "小節 101 から 7/8");
      await expect(page.locator(".song-signature-panel")).toBeVisible();
    },
  },
};

/** クリップの欄か、空のスロットの欄が出るもの。 */
const HAS_BAR = new Set(
  Object.keys(LOWER).filter((lower) => !["none", "song", "song+line", "song+flag+line"].includes(lower)),
);

const SIDE: Record<string, Opening> = {
  none: nothing,
  chain: (page) => press(page, /のデバイスチェーン$/u),
  routing: (page) => press(page, /の行き先:/u),
  sounds: (page) => press(page, "音を探す"),
};

/** 音声の設定の面。長い音の知らせ (台本 `long`) が、どの面の下にも並ぶ。 */
const setting =
  (face: string): Opening =>
  async (page) => {
    await press(page, "音声の設定");
    await press(page, face);
    await expect(page.getByLabel("長い音の知らせ", { exact: true })).toHaveCount(1);
  };
const SETTINGS: Record<string, Opening> = {
  none: nothing,
  audio: setting("Audio"),
  input: setting("Input"),
  midi: setting("MIDI"),
  map: setting("Map"),
  library: setting("Lib"),
};

const FOLD = "トラックの音作りのつまみ";
/** 帯のつまみ: 人が触らない (低い窓では、ひとりでにたたむことがある) か、自分で出したまま。 */
const STRIPS: Record<string, Opening> = { untouched: nothing, out: (page) => pressAll(page, [FOLD, FOLD]) };
const FOLLOW: Record<string, Opening> = { none: nothing, scene: (page) => press(page, "Drop のフォローアクション") };
const TOP: Record<string, Opening> = {
  none: nothing,
  punch: (page) => press(page, "パンチの範囲"),
  click: (page) => press(page, "メトロノームの設定"),
};

const isPossible = ([project = "", , lower = "", side, , strips, follow]: readonly string[]) =>
  LOWER[lower]?.on.includes(project) === true &&
  (side !== "routing" || project === "routing") &&
  // 帯とシーンは、曲の画面には無い。
  (!lower.startsWith("song") || (strips === "untouched" && follow === "none"));

const AXES = [PROJECTS, NEWS, LOWER, SIDE, SETTINGS, STRIPS, FOLLOW, TOP].map((axis) => Object.keys(axis));
const STATES = cover(AXES, isPossible, 3);

for (const state of STATES) {
  const [project = "", news = "", lower = "", side = "", settings = "", strips = "", follow = "", top = ""] = state;
  test(`every control is in reach: ${state.join(" ")}`, async ({ page }) => {
    const base = PROJECTS[project];
    const told = NEWS[news];
    if (base === undefined || told === undefined) throw new Error("表にない名前です");
    await open(page, base.script, { lenient: true, audio: "long", ...base.options });
    if (told.count > 0) {
      await page.evaluate((more) => {
        const view = window.aotoStage?.view;
        if (view === undefined) throw new Error("舞台がありません");
        // 終わった録音の知らせは、その文書でだけ出る。
        for (const result of [more.note_recorded, more.song_recorded])
          if (result !== undefined) result.document = view.document;
        Object.assign(view, more);
      }, told.view);
      // 保存の答えで、画面がいまの状態を読む。
      await press(page, "Save As");
    }
    await expect(page.locator(".bars > section")).toHaveCount(told.count);
    const openings = [STRIPS[strips], SIDE[side], FOLLOW[follow], LOWER[lower]?.show, TOP[top], SETTINGS[settings]];
    for (const opening of openings) await opening?.(page);
    // 何も開かなかったのに通ることが、ないように。
    await expect(page.locator(".roll-bar")).toHaveCount(HAS_BAR.has(lower) ? 1 : 0);
    expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
  });
}
