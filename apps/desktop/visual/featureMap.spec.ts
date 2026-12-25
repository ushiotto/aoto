// 機能地図 (docs/feature-map.md) を、動いている画面から作る。
// 部品を 1 つずつ実際に操作し、偽の API に届いた依頼を「送るもの」として記録する。
import { readFileSync, writeFileSync } from "node:fs";
import { expect, test, type Browser, type Locator, type Page } from "@playwright/test";
import { noteName } from "../src/logic/rollMath";
import { open, takeReceived } from "./app";
import { componentOf, CONTROLS, describeControl, REGIONS, type Control } from "./controls";
import { FEATURE_MAP, formatFeatureMap, neverSent, type Region, type Row } from "./featureMap";
import { chainSurveys } from "./mapChain";
import { keyRows, overlaySurveys, SHORTCUTS, type Act, type Gesture } from "./mapKeys";
import { SCRIPTS } from "./scripts/index";

/** 機能地図用の台本。名前が `<track>` などになっていて、そのまま表に出る。 */
const STATES = [SCRIPTS.map_stopped, SCRIPTS.map_playing, SCRIPTS.map_stopping];
type Script = (typeof STATES)[number];
const CLIP = "<track> シーン1 <clip>";
/** 下の帯の、音声の設定の欄を開くボタン。 */
const PREFERENCES = "音声の設定";

async function centerOf(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error("部品が画面に出ていません");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2, right: box.x + box.width };
}

const drag =
  (from: { x: number; y: number }, dx: number, dy: number): Act =>
  async (page) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(from.x + dx, from.y + dy, { steps: 4 });
    await page.mouse.up();
  };

/** その部品にできる操作。 */
async function gesturesOf(element: Locator, role: string): Promise<Gesture[]> {
  if (role === "combobox") {
    const other = await element.evaluate((node) =>
      node instanceof HTMLSelectElement ? (node.selectedIndex + 1) % node.options.length : 0,
    );
    return [{ gesture: "選択", act: () => element.selectOption({ index: other }) }];
  }
  if (role === "textbox") {
    // いつも出ている入力欄 (ループの範囲): 位置を書いて、Enter で確定する。
    const act: Act = async () => {
      await element.fill("3:1");
      await element.press("Enter");
    };
    return [{ gesture: "入力して Enter", act }];
  }
  const center = await centerOf(element);
  if (role === "slider") return [{ gesture: "上下にドラッグ", act: drag(center, 0, -12) }];
  const click = { gesture: "クリック", act: () => element.click() };
  const classes = await element.evaluate((node) => Array.from(node.classList));
  if (classes.includes("track-name")) return renameGestures(element);
  if (classes.includes("track-remove")) return removeGestures(element);
  // 空のスロット: 1 度押すと止めるだけで、ダブルクリックで作る。
  if (classes.includes("empty")) return [click, { gesture: "ダブルクリック", act: () => element.dblclick() }];
  if (!classes.includes("note")) return [click];
  return [
    click,
    { gesture: "ドラッグ", act: drag(center, 100, 0) },
    { gesture: "右端をドラッグ", act: drag({ x: center.right - 2, y: center.y }, 100, 0) },
  ];
}

/** 名前の入力欄を `start` で開き、入力して、`end` のキーで終える。 */
const type =
  (start: Act, end: string): Act =>
  async (page) => {
    await start(page);
    await page.getByRole("textbox", { name: /の新しい名前$/u }).fill("renamed");
    await page.keyboard.press(end);
  };

/** トラックの名前: その場で入力欄に替わる。Enter で確定、Escape でやめる。 */
function renameGestures(name: Locator): Gesture[] {
  return [
    { gesture: "ダブルクリックして入力、Enter", act: type(() => name.dblclick(), "Enter") },
    { gesture: "Enter か F2 を押して入力、Enter", act: type(() => name.press("F2"), "Enter") },
    { gesture: "ダブルクリックして入力、Escape", act: type(() => name.dblclick(), "Escape") },
  ];
}

/** トラックを消すボタン: 見出しがその場で確認 (Yes / No) に替わる。 */
function removeGestures(remove: Locator): Gesture[] {
  const answer =
    (choice: string): Act =>
    async (page) => {
      await remove.click();
      await page.getByRole("alertdialog").getByRole("button", { name: choice, exact: true }).click();
    };
  return [
    { gesture: "クリックして Yes", act: answer("Yes") },
    { gesture: "クリックして No", act: answer("No") },
  ];
}

/** 部品ではない操作 (役割を持たない場所のクリックと、キー)。 */
async function otherRows(page: Page): Promise<(Control & Gesture)[]> {
  const grid = page.locator(".roll-grid");
  return [
    {
      component: await componentOf(grid),
      role: "(マス目)",
      name: "ノートのグリッドの空いたマス",
      gesture: "クリック",
      act: () => grid.click({ position: { x: 8, y: 8 } }),
    },
    ...keyRows("elsewhere"),
  ];
}

/** 1 つの状態で、すべての部品を操作して回る。 */
async function survey(page: Page, state: Script): Promise<{ regions: Region[]; rows: Row[] }> {
  // 出力チャンネルの組も選べるよう、8 チャンネルのデバイスで調べる (2 チャンネルでは、選ぶ欄が無効)。
  await open(page, state, { lenient: true, audio: "pairs" });
  const rows: Row[] = [];
  /**
   * 操作の前に、ショートカットの一覧を閉じ、ピアノロールと音声の設定の欄を開いた状態へ戻す (空のスロットを押すとピアノロールが、
   * 閉じるボタンか下の帯のボタンを押すと音声の設定の欄が閉じる)。デバイスチェーンの欄は閉じておく (visual/mapChain.ts が調べる)。部品を数えたときと同じ並びにする。
   */
  const restore = async () => {
    if ((await page.getByRole("alertdialog", { name: SHORTCUTS }).count()) > 0) await page.keyboard.press("Escape");
    if ((await page.locator(".roll-bar").count()) === 0) await page.getByRole("button", { name: CLIP }).click();
    if ((await page.locator("section.chain").count()) > 0)
      await page.getByRole("button", { name: "デバイスチェーンを閉じる" }).click();
    if ((await page.locator(".prefs").count()) === 0) await page.getByRole("button", { name: PREFERENCES }).click();
  };
  const perform = async (control: Control, { gesture, act }: Gesture) => {
    await restore();
    await takeReceived(page);
    await act(page);
    const sends = (await takeReceived(page)).map((request) =>
      request.op === "dispatch" ? request.command.type : request.op,
    );
    rows.push({ ...control, name: control.name.replaceAll(noteName(48), "<pitch>"), gesture, sends });
  };

  await page.getByRole("button", { name: CLIP }).click();
  await page.getByRole("button", { name: PREFERENCES, exact: true }).click();
  const count = await page.locator(CONTROLS).count();
  for (let index = 0; index < count; index += 1) {
    await restore();
    const element = page.locator(CONTROLS).nth(index);
    const control = await describeControl(element);
    for (const gesture of await gesturesOf(element, control.role)) await perform(control, gesture);
  }
  for (const { gesture, act, ...control } of await otherRows(page)) await perform(control, { gesture, act });

  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  const regions: Region[] = [];
  for (const element of await page.locator(REGIONS).all()) {
    regions.push({
      element: await element.evaluate((node) => [node.tagName.toLowerCase(), ...node.classList].join(".")),
      component: await componentOf(element),
    });
  }
  return { regions, rows };
}

/** 同じ部品の同じ操作を 1 行にまとめる (状態によって送るものが違えば、両方を並べる)。 */
function merge(rows: Row[]): Row[] {
  const merged = new Map<string, Row>();
  for (const row of rows) {
    const key = [row.component, row.role, row.name, row.gesture].join("\n");
    const sends = [...(merged.get(key)?.sends ?? []), ...row.sends];
    merged.set(key, { ...row, sends: Array.from(new Set(sends)) });
  }
  return Array.from(merged.values());
}

/** ほかと何も分け合わないページ (別のコンテキスト) を 1 つ開いて調べ、終わったら閉じる。 */
async function onOwnPage<Found>(browser: Browser, look: (page: Page) => Promise<Found>): Promise<Found> {
  const context = await browser.newContext();
  try {
    return await look(await context.newPage());
  } finally {
    await context.close();
  }
}

test("docs/feature-map.md lists every control of the running GUI and what it sends", async ({ browser }, testInfo) => {
  // 部品が増えるほど長くかかるので、状態ごとの調査とダイアログを、並べて調べる。結果の順は、終わった順ではなく、書いた順。
  const [surveys, chains, overlays] = await Promise.all([
    Promise.all(STATES.map((state) => onOwnPage(browser, (page) => survey(page, state)))),
    Promise.all(chainSurveys(SCRIPTS.map_stopped).map((look) => onOwnPage(browser, look))),
    Promise.all(overlaySurveys(SCRIPTS.map_stopped).map((look) => onOwnPage(browser, look))),
  ]);
  const rows = merge([...surveys.flatMap((found) => found.rows), ...chains.flat(), ...overlays.flat()]);
  const actual = formatFeatureMap(surveys[0]?.regions ?? [], rows);

  expect(
    neverSent(rows),
    "画面から送れるはずの Command (src/cliOnly.ts に無いもの) のうち、機能地図のどの操作からも送られなかったものがあります。新しい操作がボタン・選択・スライダー以外 (ドラッグやキーなど) なら visual/featureMap.spec.ts の gesturesOf / otherRows (デバイスチェーンの欄なら visual/mapChain.ts) に足し、特定の状態でしか出ないなら crates/aoto-harness/tests/gui_scripts.rs の map_* に、その状態を足してください。",
  ).toEqual([]);

  if (testInfo.config.updateSnapshots === "all" || testInfo.config.updateSnapshots === "changed") {
    // 同じ中身なら書かない: 画面を撮る検査 (tour) が、同時に読んでいることがある。
    if (readFileSync(FEATURE_MAP, "utf8") !== actual) writeFileSync(FEATURE_MAP, actual);
    return;
  }
  expect(
    actual,
    "docs/feature-map.md が、動いている画面と違います。画面の部品を足した・消した・名前を変えたなら、scripts/update-visual.sh で作り直し、差分をコミットしてください (手で書き換えない)。",
  ).toBe(readFileSync(FEATURE_MAP, "utf8"));
});
