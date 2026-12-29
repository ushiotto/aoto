// スクリーンショット用のビルド (visual/dist) を、台本つきでページに開く。
import { join } from "node:path";
import { expect, type Page } from "@playwright/test";
import type { Request } from "../src/types";
import { AUDIO_SCRIPTS } from "./scripts/audio";
import { DIALOG_SCRIPTS } from "./scripts/dialogs";
import type { Arranged, DocumentScript, HeldDevice, NoteAct, Place, Press, Script, Stage } from "./stage";

const DIST = join(import.meta.dirname, "dist");
/** サーバーは立てない。この架空の場所への要求に、visual/dist のファイルを返す。 */
const ORIGIN = "http://aoto.test";
/** 画面が使う字の太さ (src/styles.css)。 */
const FONTS = ['400 12px "JetBrains Mono"', '700 12px "JetBrains Mono"'];

/** 舞台の文書の名前。画面からの依頼には、これと、そのときの revision が前提として付く。 */
export const DOCUMENT = "00000000000000a1.0";

interface Options {
  path?: string | null;
  lenient?: boolean;
  /** 保存していない変更がある状態で始める。 */
  dirty?: boolean;
  /** 音声の台本 (visual/scripts/audio.ts)。書かなければ、既定の出力で動いている状態。 */
  audio?: keyof typeof AUDIO_SCRIPTS;
  /** 文書の台本 (visual/scripts/dialogs.ts)。書けば、最初の状態は、この台本のもの (`script`・`path`・`dirty` は使わない)。 */
  dialogs?: keyof typeof DIALOG_SCRIPTS;
}

const documentScript = (name: Options["dialogs"]): DocumentScript | undefined =>
  name === undefined ? undefined : DIALOG_SCRIPTS[name];

/** 台本の最初の状態で画面を開き、描き終わる (プロジェクトが出て、フォントが読み込まれる) まで待つ。 */
export async function open(
  page: Page,
  script: Script,
  { path = null, lenient = false, dirty = false, audio = "running", dialogs }: Options = {},
) {
  const scripted = documentScript(dialogs);
  const stage: Stage = {
    view: scripted?.start ?? {
      document: DOCUMENT,
      sequence: "0",
      project: script.project,
      revision: script.revision,
      runtime: script.runtime,
      playhead: script.playhead,
      refused_routes: script.refused_routes ?? [],
      refused_adds: script.refused_adds ?? [],
      refused_keys: script.refused_keys ?? [],
      path,
      dirty,
      protection: { state: "protected" },
    },
    meters: script.meters,
    audio: AUDIO_SCRIPTS[audio].report,
    audioSteps: AUDIO_SCRIPTS[audio].steps,
    steps: script.steps,
    documentSteps: scripted?.steps ?? [],
    outlines: scripted?.outlines ?? [],
    ...(scripted?.input && { input: scripted.input }),
    lenient,
    received: [],
  };
  await page.route(`${ORIGIN}/**`, (route) => {
    const { pathname } = new URL(route.request().url());
    return route.fulfill({ path: join(DIST, pathname === "/" ? "index.html" : pathname) });
  });
  await page.addInitScript((initial) => {
    window.aotoStage = initial;
  }, stage);
  await page.goto(ORIGIN);
  await page.getByRole("heading", { name: "aoto" }).waitFor();
  const missing = await page.evaluate(async (fonts) => {
    await Promise.all(fonts.map((font) => document.fonts.load(font)));
    await document.fonts.ready;
    return fonts.filter((font) => !document.fonts.check(font));
  }, FONTS);
  if (missing.length > 0) {
    throw new Error(
      `フォントを読み込めませんでした: ${missing.join(", ")}。src/styles.css の @font-face と src/assets/fonts を確かめてください。`,
    );
  }
}

/** 画面から届いた依頼を取り出し、記録を空にする。 */
export function takeReceived(page: Page) {
  return page.evaluate(() => window.aotoStage?.received.splice(0) ?? []);
}

/** 届いた依頼を、機能地図の「送るもの」の書き方にする (Command の type か、`Request` の op)。 */
export const sendsOf = (received: Request[]) =>
  received.map((request) => (request.op === "dispatch" ? request.command.type : request.op));

/** 開いているクリップの、`marker` 番め (1 始まり) のワープのマーカーを選ぶ。何も送らない。 */
export async function showMarker(page: Page, marker: number) {
  const strip = page.getByRole("listbox", { name: "ワープのマーカー" });
  await strip.focus();
  // oxlint-disable-next-line no-await-in-loop -- キーは 1 つずつ順に押す
  for (let at = 0; at < marker; at += 1) await page.keyboard.press("Meta+ArrowRight");
  await expect(page.locator(".marker.chosen")).toHaveCount(1);
  expect(await takeReceived(page)).toEqual([]);
}

/** `at` を掴み、離さずに `by` だけ動かす (px)。 */
async function grabAndMove(page: Page, [x, y]: readonly [number, number], by: { x: number; y: number }) {
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + by.x, y + by.y, { steps: 2 });
}

/** 選んだワープのマーカーを掴み、`px` だけ右へ運ぶ。離さないので、何も送らない。 */
export async function dragMarker(page: Page, px: number) {
  const box = await page.locator(".marker.chosen").boundingBox();
  if (box === null) throw new Error("選んだマーカーがありません");
  await grabAndMove(page, [box.x + box.width / 2, box.y + box.height / 2], { x: px, y: 0 });
  await expect(page.locator(".marker-strip.dragging")).toHaveCount(1);
  expect(await takeReceived(page)).toEqual([]);
}

/** 曲の画面で、目盛りを引いているところか、矢印を順に押して配置を選んだところにする。 */
export async function actOnSong(page: Page, act: { from: number; to: number } | { keys: string[] }) {
  await page.locator("main.song").focus();
  // oxlint-disable-next-line no-await-in-loop -- キーは 1 つずつ順に押す
  for (const key of "keys" in act ? act.keys : []) await page.keyboard.press(key);
  if ("from" in act) await pullLoop(page, act);
  else await expect(page.locator(".song-chosen")).toHaveCount(1);
  expect(await takeReceived(page)).toEqual([]);
}

/** 曲の目盛りの `from` を掴み、`to` まで引く (幅の割合)。離さないので、何も送らない。 */
async function pullLoop(page: Page, { from, to }: { from: number; to: number }) {
  const box = await page.locator(".song-ruler").boundingBox();
  if (box === null) throw new Error("曲の目盛りがありません");
  await grabAndMove(page, [box.x + box.width * from, box.y + box.height / 2], { x: box.width * (to - from), y: 0 });
  await expect(page.locator(".song-ruler.pulling")).toHaveCount(1);
}

/** 開いているクリップで、先 `target` の欄を開き、`point` 番めの点を選ぶ。何も送らない。 */
export async function showLane(page: Page, { target, point = 0 }: { target: string; point?: number }) {
  await takeReceived(page);
  const option = page.locator(".lane-pick option").filter({ hasText: target });
  await page.getByRole("combobox", { name: "エンベロープ" }).selectOption((await option.getAttribute("value")) ?? "");
  const plot = page.getByRole("listbox", { name: "エンベロープの点" });
  await expect(plot).toBeVisible();
  if (point > 0) await plot.focus();
  // oxlint-disable-next-line no-await-in-loop -- キーは 1 つずつ順に押す
  for (let at = 0; at < point; at += 1) await page.keyboard.press("Meta+ArrowRight");
  await expect(page.locator(".lane-point.active")).toHaveCount(point > 0 ? 1 : 0);
  expect(await takeReceived(page)).toEqual([]);
}

/** 運べるもの: スロットのクリップか、一覧の見つけた音。 */
export const grippable = (page: Page, from: string | { sound: string }) =>
  typeof from === "string"
    ? page.getByRole("button", { name: from, exact: true })
    : page.getByRole("option", { name: from.sound });

/** `track` の行き先の欄を開く。何も送らない。 */
export async function openRouting(page: Page, track: string) {
  await takeReceived(page);
  await page.getByRole("button", { name: new RegExp(`^${track} の行き先:`, "u") }).click();
  await expect(page.getByRole("region", { name: "行き先" })).toBeVisible();
  expect(await takeReceived(page)).toEqual([]);
}

/** `track` のデバイスチェーンの欄を開き、`device` のつまみを出す (`folded` なら、ラックのチェーンを、すべてたたむ。`press` は、そのあと押すボタン)。何も送らない。 */
export async function openChain(page: Page, chain: { track: string; device: string } & Arranged) {
  await takeReceived(page);
  await page.getByRole("button", { name: `${chain.track} のデバイスチェーン`, exact: true }).click();
  const panel = page.getByRole("region", { name: "デバイスチェーン" });
  await panel.getByRole("button", { name: `${chain.track} ${chain.device}`, exact: true }).click();
  await expect(panel.locator(".device.open")).toHaveCount(1);
  if (chain.folded) {
    const unfolded = panel.locator(".rack-chain[aria-expanded=true]");
    await unfolded.evaluateAll((rows) => {
      for (const row of rows) if (row instanceof HTMLElement) row.click();
    });
    await expect(unfolded).toHaveCount(0);
  }
  if (chain.press !== undefined) await panel.getByRole("button", { name: chain.press, exact: true }).click();
  expect(await takeReceived(page)).toEqual([]);
}

/** `presses` を、順に押す・選ぶ。 */
export async function pressAll(page: Page, presses: readonly Press[]): Promise<void> {
  /* oxlint-disable no-await-in-loop -- 前に押したものが出す部品を、次に押す */
  for (const press of presses) {
    if (typeof press === "string") await page.getByRole("button", { name: press, exact: true }).click();
    else await page.getByRole("combobox", { name: press.list, exact: true }).selectOption({ label: press.option });
  }
  /* oxlint-enable no-await-in-loop */
}

/** はじめのノートを掴んで、離さずに動かす。 */
async function pullNote(page: Page, by: { x: number; y: number }): Promise<void> {
  const note = await page.locator(".note").first().boundingBox();
  if (note === null) throw new Error("ノートが画面に出ていません");
  await grabAndMove(page, [note.x + 3, note.y + note.height / 2], by);
}

export async function actOnNotes(page: Page, { all, frame, pull, copy, louder, higher }: NoteAct): Promise<void> {
  await takeReceived(page);
  const grid = page.locator(".roll-grid");
  const box = await grid.boundingBox();
  if (box === null) throw new Error("ピアノロールが画面に出ていません");
  if (all) {
    await page.locator(".roll").focus();
    await page.keyboard.press("Meta+a");
    await expect(page.locator(".note.chosen").first()).toBeVisible();
  }
  if (frame) {
    const at = ([x, y]: Place) => [box.x + box.width * x, box.y + box.height * y] as const;
    await page.mouse.move(...at(frame.from));
    await page.mouse.down();
    await page.mouse.move(...at(frame.to), { steps: 2 });
    await expect(page.locator(".note-frame")).toHaveCount(1);
  }
  if (pull) {
    await pullNote(page, pull);
    await expect(page.locator(".note.dragging").nth(1)).toBeVisible();
  }
  if (copy) {
    await page.keyboard.down("Alt");
    await pullNote(page, copy);
    await expect(page.locator(".note.copying").nth(1)).toBeVisible();
  }
  if (louder !== undefined) {
    const first = page.locator(".velocity > div").first();
    // 最小の窓では、強さの欄は下に隠れている。
    await first.scrollIntoViewIfNeeded();
    const bar = await first.boundingBox();
    if (bar === null) throw new Error("強さの棒が画面に出ていません");
    await grabAndMove(page, [bar.x + 2, bar.y + 1], { x: 0, y: -louder });
    await expect(page.locator(".velocity.dragging").nth(1)).toBeVisible();
  }
  if (higher) await page.getByRole("button", { name: "表示を 1 オクターブ上げる" }).click();
  expect(await takeReceived(page)).toEqual([]);
}

/** 撮る前の、ポインターの置き場所: マーカーかデバイスを掴んだままにするか、何の上にもない隅。 */
export async function holdStill(page: Page, marker?: Parameters<typeof dragMarker>[1], held?: HeldDevice) {
  if (marker !== undefined) await dragMarker(page, marker);
  else if (held === undefined) await page.mouse.move(0, 0);
  else await holdDevice(page, held);
}

async function holdDevice(page: Page, held: HeldDevice) {
  const panel = page.locator("section.chain");
  await takeReceived(page);
  await panel.getByRole("button", { name: `${held.device} を並べ替える`, exact: true }).hover();
  await page.mouse.down();
  await panel.getByRole("button", { name: held.over, exact: true }).hover({ force: true });
  await expect(panel.locator(".device.dragging")).toHaveCount(1);
  expect(await takeReceived(page)).toEqual([]);
}
