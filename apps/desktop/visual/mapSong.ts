// 機能地図 (docs/feature-map.md) の、曲の画面の行: 部品と、中だけで効くキーと、目盛りの上の手つき。
import type { Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { componentOf } from "./controls";
import type { Row } from "./featureMap";
import { keyRows } from "./mapKeys";
import { centerOf, drag } from "./mapNotes";
import { panelSurvey } from "./mapPanel";
import { SLICE, type Survey } from "./mapParts";
import { SONG } from "./mapSession";
import type { Script } from "./stage";

/** 音のある長い曲の、はじめの拍子の変化。 */
const FLAG = "小節 101 から 7/8";
/** 同じ曲の、はじめのテンポの変化。 */
const TEMPO = "51:1:000 から 92.5 BPM";
/** 開いた配置の、中身の始まりの欄。 */
const OFFSET = "中身の始まり (拍)";
type Acted = ReturnType<typeof keyRows>[number];

/** 目盛りの上の手つき。 */
async function rulerRows(page: Page) {
  const ruler = page.locator(".song-ruler");
  const place = { component: await componentOf(ruler), role: "(目盛り)", name: "曲の目盛り" };
  const from = await centerOf(ruler);
  return [
    { ...place, gesture: "クリック", act: () => ruler.click() },
    { ...place, gesture: "ドラッグ", act: drag(from, 200, 0) },
  ];
}

/** 曲の全体の帯の手つき。どれも、見ているところが替わるだけ。 */
async function overviewRows(page: Page) {
  const strip = page.locator(".overview-strip");
  const place = { component: await componentOf(strip), role: "(帯)", name: "曲の全体" };
  const from = await centerOf(strip);
  return [
    { ...place, gesture: "枠の外をクリック", act: () => strip.click() },
    { ...place, gesture: "枠を下か上へドラッグ (拡大・縮小)", act: drag(from, 0, 90) },
    { ...place, gesture: "枠か、その端を左右にドラッグ", act: drag(from, 100, 0) },
  ];
}

/** `key` を押しながらの手つき。 */
const held = (page: Page, key: string, act: (page: Page) => Promise<unknown>) => async () => {
  await page.keyboard.down(key);
  await act(page);
  await page.keyboard.up(key);
};

/** 配置をすべて選んでからの手つき。 */
const onAll = (page: Page, act: (page: Page) => Promise<unknown>) => async () => {
  await page.locator(SONG).focus();
  await page.keyboard.press("Meta+a");
  await act(page);
};

/** 配置の上の手つき。押すと、選んで下の欄に開く。 */
async function placementRows(page: Page) {
  const own = page.locator(".song-name").first();
  const box = await own.boundingBox();
  if (!box) throw new Error("曲の配置がありません");
  const place = { component: await componentOf(own), role: "(配置)", name: "曲に置いたもの" };
  const from = await centerOf(own);
  return [
    { ...place, gesture: "クリック", act: () => own.click() },
    { ...place, gesture: "ドラッグ", act: drag(from, 200, 0) },
    { ...place, gesture: "⌥ を押しながらドラッグ", act: held(page, "Alt", drag(from, 400, 0)) },
    { ...place, gesture: "⌘A ですべて選んでドラッグ", act: onAll(page, drag(from, 200, 0)) },
    {
      ...place,
      gesture: "⌘A ですべて選んで Delete",
      act: onAll(page, () => page.keyboard.press("Delete")),
    },
    { ...place, gesture: "端をドラッグ", act: drag({ x: box.x + 2, y: from.y }, 100, 0) },
    {
      component: "PlaceOffset",
      role: "textbox",
      name: OFFSET,
      gesture: "配置を選んで開き、別の拍を打って Enter",
      act: async () => {
        await own.click();
        const field = page.getByRole("textbox", { name: OFFSET });
        await field.fill("1.5");
        await field.press("Enter");
      },
    },
  ];
}

/** 音の配置だけにある手つき: 上の角と、下の欄と、キー。 */
async function fadeRows(page: Page) {
  const own = page.locator(".song-name.audio").first();
  const place = { component: await componentOf(own), role: "(配置)", name: "曲に置いた音" };
  const from = await centerOf(own.locator(".song-grip").first());
  return [
    { ...place, gesture: "上の角 (フェードの切れ目) をドラッグ", act: drag(from, 60, 0) },
    ...["入り", "終わり"].map((side) => {
      const name = `${side}のフェード (拍)`;
      return {
        component: "PlaceFades",
        role: "textbox",
        name,
        gesture: "音の配置を選んで開き、別の拍を打って Enter",
        act: async () => {
          await own.click();
          const field = page.getByRole("textbox", { name });
          await field.fill("8");
          await field.press("Enter");
        },
      };
    }),
  ];
}

/** 目盛りの上の旗。 */
const flagRows = (flag: string, name: string) => async (page: Page) => {
  const own = page.getByRole("button", { name: flag, exact: true });
  const place = { component: await componentOf(own), role: "button", name };
  const from = await centerOf(own);
  return [
    { ...place, gesture: "クリック", act: () => own.click() },
    { ...place, gesture: "ドラッグ", act: drag(from, 100, 0) },
  ];
};

/** ループの範囲の時間を入れる・抜くボタン。動かすもののある曲でだけ、送る。 */
async function timeRows(page: Page) {
  const row = async (name: string, gesture: string, clickCount: number) => {
    const button = page.getByRole("button", { name, exact: true });
    const act = () => button.click({ clickCount });
    return { component: await componentOf(button), role: "button", name, gesture, act };
  };
  return [
    await row("ループの範囲の時間を入れる", "後ろに動かすものがあるときにクリック", 1),
    await row("ループの範囲の時間を抜く", "何かを消すなら、2 度クリック", 2),
  ];
}

/** 1 つずつ押して、送るものを書き留める調査。 */
const actsSurvey = (id: string, state: Script, rowsOf: (page: Page) => Promise<Acted[]>): Survey => ({
  id,
  size: SLICE,
  items: async (page) => {
    await open(page, state, { lenient: true });
    await page.getByRole("button", { name: "Song", exact: true }).click();
    return (await rowsOf(page)).map(({ act, ...row }) => async (): Promise<Row[]> => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

/** `placed` は、配置のある曲。`faded` は、フェードの付いた音のある曲。 */
export const songSurveys = (state: Script, placed: Script, faded: Script): Survey[] => [
  panelSurvey("song", state, SONG, ["Song"]),
  actsSurvey("song-others", state, async (page) => [...(await rulerRows(page)), ...(await overviewRows(page))]),
  actsSurvey("song-placements", placed, async (page) => [
    ...(await placementRows(page)),
    ...(await timeRows(page)),
    ...keyRows("song"),
  ]),
  actsSurvey("song-fades", faded, fadeRows),
  actsSurvey("song-flags", faded, flagRows(FLAG, "拍子の変化")),
  actsSurvey("song-tempo-flags", faded, flagRows(TEMPO, "テンポの変化")),
  panelSurvey("song-signature", faded, ".song-signature-panel", ["Song", FLAG]),
  panelSurvey("song-tempo", faded, ".song-signature-panel", ["Song", TEMPO]),
];
