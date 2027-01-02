// 最小の窓で真ん中 (.stage) がスクロールするとき: 中の欄のスクロールが人を閉じ込めず、フォーカスが移った部品は見えるところへ来て、
// 鳴っているあいだも、見ているところは動かない。欄が入りきることは panelReach.spec.ts が見る。
import { expect, test, type Page } from "@playwright/test";
import { ROW_HEIGHT } from "../src/logic/rollMath";
import { openState } from "./panels";

const SESSION = ["clips", "all", "note", "none", "audio", "out", "none", "none"];
const SONG = ["song", "all", "song+clip", "none", "audio", "untouched", "none", "none"];
/** 編集に要る、ノートの行の数。 */
const ROWS = 6;

const edgesOf = (page: Page, part: string) =>
  page.locator(part).evaluate((box) => {
    const { top, bottom } = box.getBoundingClientRect();
    return { top, bottom };
  });
const scrolled = (page: Page) => page.locator(".stage").evaluate((stage) => stage.scrollTop);
const scrollStage = (page: Page, top: number) =>
  page.locator(".stage").evaluate((stage, to) => {
    stage.scrollTo(0, to);
  }, top);

/** `part` の、真ん中の欄の中で見えているところの真ん中へ、ポインターを運ぶ。 */
async function pointAt(page: Page, part: string) {
  const [inner, stage] = await Promise.all([part, ".stage"].map((name) => page.locator(name).boundingBox()));
  if (!inner || !stage) throw new Error(`${part} がありません`);
  const top = Math.max(inner.y, stage.y);
  const bottom = Math.min(inner.y + inner.height, stage.y + stage.height);
  expect(bottom - top, `${part} が見えていない`).toBeGreaterThan(20);
  await page.mouse.move(inner.x + 8, (top + bottom) / 2);
}

/** ホイールを 1 度ずつ、`until` になるまで回す。続けて回したぶんは、はじめの欄のものになるので、間をおく。 */
async function turnUntil(page: Page, by: number, until: (top: number) => boolean) {
  await expect
    .poll(
      async () => {
        await page.mouse.wheel(0, by);
        return until(await scrolled(page));
      },
      { intervals: [300], timeout: 8_000 },
    )
    .toBe(true);
}

for (const [name, state, upper] of [
  ["session", SESSION, ".session"],
  ["song", SONG, ".song-rows"],
] as const) {
  test(`the wheel leaves every inner scroller at its end: ${name}`, async ({ page }) => {
    await openState(page, state);
    await scrollStage(page, 0);
    await pointAt(page, upper);
    await turnUntil(page, 600, (top) => top > 0);
    await scrollStage(page, 10_000);
    const bottom = await scrolled(page);
    expect(bottom).toBeGreaterThan(0);
    await pointAt(page, ".roll");
    await turnUntil(page, -600, (top) => top < bottom);
  });

  test(`what takes the focus comes into view, down and up: ${name}`, async ({ page }) => {
    test.setTimeout(60_000);
    await openState(page, state);
    for (const [key, from] of [
      ["Tab", "first"],
      ["Shift+Tab", "last"],
    ] as const) {
      await page.evaluate((end) => {
        const all = [...document.querySelectorAll<HTMLElement>(".stage :is(button, input, select, [tabindex='0'])")];
        const open = all.filter((one) => one.tabIndex >= 0 && !one.matches(":disabled") && one.checkVisibility());
        open.at(end === "first" ? 0 : -1)?.focus();
      }, from);
      await scrollStage(page, from === "first" ? 10_000 : 0);
      const hidden: string[] = [];
      let steps = 0;
      for (; steps < 400; steps += 1) {
        await page.keyboard.press(key);
        const found = await page.evaluate(() => {
          const stage = document.querySelector(".stage");
          const own = document.activeElement;
          if (!(own instanceof HTMLElement) || stage?.contains(own) !== true) return null;
          // 見るのは上下だけ: 横へは、先に運んでおく。
          const session = own.closest(".session");
          session?.scrollBy(own.getBoundingClientRect().left - session.getBoundingClientRect().left - 20, 0);
          const box = own.getBoundingClientRect();
          const port = stage.getBoundingClientRect();
          const what = own.getAttribute("aria-label") ?? own.textContent.slice(0, 20);
          // 図や一覧は、それだけで欄より高いことがある。
          if (box.height > 60) return { what, seen: box.bottom > port.top && box.top < port.bottom };
          const x = (box.left + box.right) / 2;
          const seen = [box.top + 2, box.bottom - 2].every((y) => {
            const top = document.elementFromPoint(x, y);
            return own.contains(top) || own.closest("label")?.contains(top) === true;
          });
          return { what, seen };
        });
        if (found === null) break;
        if (!found.seen) hidden.push(`${key} ${found.what}`);
      }
      expect(steps).toBeGreaterThan(20);
      expect(hidden).toEqual([]);
    }
  });

  test(`the sight stays where it is while the song plays: ${name}`, async ({ page }) => {
    await openState(page, state);
    await scrollStage(page, 10_000);
    const before = await scrolled(page);
    expect(before).toBeGreaterThan(0);
    const place = page.locator(".position");
    let last = await place.innerText();
    for (const beats of [4, 40, 400]) {
      await page.evaluate((at) => {
        const view = window.aotoStage?.view;
        if (view === undefined) throw new Error("舞台がありません");
        view.runtime.transport.playing = true;
        view.playhead = { ...view.playhead, beats: at };
      }, beats);
      await page.getByRole("button", { name: "Save As" }).dispatchEvent("click");
      await expect(place).not.toHaveText(last);
      last = await place.innerText();
      expect(await scrolled(page)).toBe(before);
    }
    await expect(page.getByRole("button", { name: /^(?:停止|Stop)$/u })).toBeVisible();
  });
}

for (const [name, dialogs, right, bar] of [
  ["one line of buttons", "clips", 0, 48],
  ["two lines of buttons", "notes_over", 6, 84],
] as const)
  test(`the roll shows enough rows to edit in together with the velocities: ${name}`, async ({ page }) => {
    await openState(page, SESSION, dialogs);
    await page.getByRole("main").focus();
    for (let at = 0; at < right; at += 1) await page.keyboard.press("ArrowRight");
    await expect(page.locator(".roll-bar")).toHaveCSS("height", `${String(bar)}px`);
    await page.locator(".roll-velocity").evaluate((lane) => {
      lane.scrollIntoView({ block: "end" });
    });
    const [grid, lane, head, stage] = await Promise.all([
      edgesOf(page, ".roll-grid"),
      edgesOf(page, ".roll-velocity"),
      edgesOf(page, ".roll-bar"),
      edgesOf(page, ".stage"),
    ]);
    expect(lane.bottom).toBeLessThanOrEqual(stage.bottom + 1);
    expect(lane.top).toBeGreaterThanOrEqual(head.bottom);
    const rows = (grid.bottom - Math.max(grid.top, head.bottom, stage.top)) / ROW_HEIGHT;
    expect(rows).toBeGreaterThanOrEqual(ROWS);
  });
