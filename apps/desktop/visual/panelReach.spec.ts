// 最小の窓で、何をいくつ開いても、どの部品も、見えているか、スクロールすれば見えること。足りない高さは、どれかが譲る (src/styles/frame.css)。
// 開けるものの組み合わせは数千になるので、少しの状態だけを回る。画像は撮らない。ふだんは、どの 2 つの組も 1 度は一緒に開くように選び、
// どの 3 つの組もは、毎晩 (.github/workflows/nightly.yml) と、手で: AOTO_PANEL_WAYS=3 npm run visual -- panelReach
// ダイアログは、visual/tour.spec.ts が 1 つずつ、この大きさで確かめる。
import { expect, test } from "@playwright/test";
import { cover } from "./cover";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { AXES, isPossible, openState } from "./panels";

for (const state of cover(AXES, isPossible, Number(process.env["AOTO_PANEL_WAYS"] ?? 2)))
  test(`every control is in reach: ${state.join(" ")}`, async ({ page }) => {
    await openState(page, state);
    expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
  });
