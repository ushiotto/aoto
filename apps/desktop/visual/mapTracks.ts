// 機能地図 (docs/feature-map.md) の、トラックの並びの行: 見出しのキーと、名前のドラッグ。何本も並んでいるプロジェクトで調べる。
import { open, sendsOf, takeReceived } from "./app";
import { describeControl } from "./controls";
import { drag } from "./mapActs";
import { keyRows } from "./mapKeys";
import type { Survey } from "./mapParts";
import type { Script } from "./stage";

export const trackSurvey = (state: Script): Survey => ({
  id: "track-places",
  size: 6,
  items: async (page) => {
    const opened = () => open(page, state, { lenient: true });
    await opened();
    const name = page.locator(".tracks .track-name").first();
    const width = (await page.locator(".tracks .column").first().boundingBox())?.width ?? 0;
    const rows = [
      ...keyRows("track"),
      { ...(await describeControl(name)), gesture: "左右にドラッグ", act: drag(name, 1.5 * width, 0) },
    ];
    return rows.map(({ act, ...row }) => async () => {
      await opened();
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});
