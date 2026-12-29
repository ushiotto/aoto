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

const othersSurvey = (state: Script): Survey => ({
  id: "song-others",
  size: SLICE,
  items: async (page) => {
    await open(page, state, { lenient: true });
    await page.getByRole("button", { name: "Song", exact: true }).click();
    return [...(await rulerRows(page)), ...keyRows("song")].map(({ act, ...row }) => async (): Promise<Row[]> => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

export const songSurveys = (state: Script): Survey[] => [
  panelSurvey("song", state, SONG, ["Song"]),
  othersSurvey(state),
];
