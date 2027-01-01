// 機能地図 (docs/feature-map.md) の、クリップのエンベロープの欄の行。どの操作も、欄を開き直して 1 つずつ。
import type { Locator, Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import { keyRows, type Act, type Gesture } from "./mapKeys";
import type { Survey } from "./mapParts";
import { CLIP, ENVELOPE } from "./mapSession";
import type { Script } from "./stage";

const PLOT = ".lane-plot";

/** 先 `target` (名前の一部) の欄を開き、1 つめの点を選ぶ。 */
async function openLane(page: Page, state: Script, target: string) {
  await open(page, state, { lenient: true });
  await page.getByRole("button", { name: CLIP }).click();
  const option = page.locator(`.lane-pick option[value*="${target}"]`);
  await page.getByRole("combobox", { name: ENVELOPE }).selectOption((await option.getAttribute("value")) ?? "");
  await page.locator(PLOT).focus();
  await page.keyboard.press("Meta+ArrowRight");
}

/** 曲の画面の下に、線の欄を開き、1 つめの点を選ぶ。 */
async function openSongLine(page: Page, state: Script, target: string) {
  await open(page, state, { lenient: true });
  await page.getByRole("button", { name: "Song", exact: true }).click();
  await page.locator("main.song").focus();
  await page.keyboard.press("a");
  await page.getByRole("combobox", { name: "線の値" }).selectOption(target);
  await page.locator(PLOT).focus();
  await page.keyboard.press("Meta+ArrowRight");
}

/** 絵の中の (拍 / 4, 高さ) の割合の位置から、(dx, dy) だけドラッグする。 */
const drag =
  (
    plot: Locator,
    [left, top]: readonly [number, number],
    dx: number,
    dy: number,
    modifiers: ("Shift" | "Alt")[] = [],
  ): Act =>
  async (page) => {
    const box = await plot.boundingBox();
    if (!box) throw new Error("エンベロープの絵が画面に出ていません");
    const [x, y] = [box.x + box.width * left, box.y + box.height * top];
    for (const key of modifiers) await page.keyboard.down(key);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 2 });
    await page.mouse.up();
    for (const key of modifiers) await page.keyboard.up(key);
  };

/** 押すと打ち込める部品: 出る欄の名前と、打つもの。 */
const TYPED: Readonly<Record<string, { name: string; text: string }>> = {
  選んだ点の値を打ち込む: { name: "選んだ点の新しい値", text: "L20" },
  次の点までの曲がりを打ち込む: { name: "次の点までの新しい曲がり", text: "50" },
};

/** その部品にできる操作。map_envelope の台本のパンの線は、拍 0 (C)・1 (R50)・3 (L50) に点を持つ (4 拍)。map_song_line は、その 8 倍 (32 拍)。 */
function gesturesOf(element: Locator, name: string, role: string): Gesture[] {
  if (role === "listbox")
    return [
      { gesture: "点のないところを押す", act: drag(element, [0.5, 0.1], 0, 0) },
      { gesture: "点をドラッグ", act: drag(element, [0.25, 0.27], 30, 0) },
      { gesture: "⇧ を押して点を選び、まとめてドラッグ", act: drag(element, [0.25, 0.27], 60, 0, ["Shift"]) },
      { gesture: "⌥ を押して、線を上・下へドラッグ", act: drag(element, [0.4, 0.5], 0, 20, ["Alt"]) },
    ];
  // どれも、2 つは選べる。
  if (role === "combobox")
    return [
      {
        gesture: "選択",
        act: async () => element.selectOption({ index: Math.min(2, (await element.locator("option").count()) - 1) }),
      },
    ];
  const press: Gesture = { gesture: "クリック", act: () => element.click() };
  const field = TYPED[name];
  if (field === undefined) return [press];
  const act: Act = async (page) => {
    await element.click();
    await page.getByRole("textbox", { name: field.name }).fill(field.text);
    await page.keyboard.press("Enter");
  };
  return [{ gesture: "クリックして入力、Enter", act }];
}

/** 欄の `selector` に当たる部品。操作のたびに、欄を開き直す。 */
const partSurvey = (id: string, state: Script, target: string, selector: string, opening = openLane): Survey => ({
  id,
  size: 1,
  items: async (page) => {
    await opening(page, state, target);
    const count = await page.locator(selector).count();
    return Array.from({ length: count }, (_, index) => async () => {
      const element = page.locator(selector).nth(index);
      const control = await describeControl(element);
      const rows = [];
      for (const { gesture, act } of gesturesOf(element, control.name, control.role)) {
        await opening(page, state, target);
        await takeReceived(page);
        await act(page);
        rows.push({ ...control, gesture, sends: sendsOf(await takeReceived(page)) });
      }
      return rows;
    });
  },
});

/** 欄の中だけで効くキー。 */
const keySurvey = (state: Script): Survey => ({
  id: "envelope-keys",
  size: 1,
  items: async (page) => {
    await openLane(page, state, "track_mix/pan");
    return keyRows("lane").map(({ act, ...row }) => async () => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

/** 手で上書きした値を、エンベロープに戻すボタン。上書きがあるあいだだけ出る。 */
export const byHandSurvey = (state: Script): Survey => partSurvey("by-hand", state, "track_mix/pan", "button.by-hand");

/** 曲の時間の線の欄。 */
export const songLineSurvey = (state: Script): Survey =>
  partSurvey("song-line", state, "track_mix/pan", `.song-line :is(${CONTROLS})`, openSongLine);

export const laneSurveys = (state: Script): Survey[] => [
  partSurvey("envelope", state, "track_mix/pan", `.lane :is(${CONTROLS})`),
  partSurvey("envelope-choice", state, "/filter", ".lane-tools select"),
  keySurvey(state),
];
