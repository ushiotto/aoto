// 最小の窓で、100,000 個の一覧の行の高さが変わらず、終わりまでキーで送れて、そこまで読めること。
import { expect, test } from "@playwright/test";
import { FILTER_LABELS } from "../src/logic/soundFilter";
import { PAGE, ROW_HEIGHT } from "../src/logic/sounds";
import { open } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { DIALOG_SCRIPTS } from "./scripts/dialogs";
import { SCRIPTS } from "./scripts/index";

const MANY = 100_000;

test("the end of a hundred thousand rows is in reach of the keyboard, and is read", async ({ page }) => {
  test.setTimeout(60_000);
  await open(page, SCRIPTS.demo, { path: null, dialogs: "sounds" });
  // 台本のはじめの答えを、`MANY` 個の音の、`PAGE` 個ずつのページにする。
  await page.evaluate(
    ({ matched, size }) => {
      const stage = window.aotoStage;
      const step = stage?.documentSteps[0];
      if (stage === undefined || step === undefined || !("view" in step)) throw new Error("台本が違います");
      const { sounds } = step.view;
      const [sound] = sounds?.page?.sounds ?? [];
      if (sounds === undefined || sound === undefined) throw new Error("台本に音がありません");
      stage.documentSteps = Array.from({ length: matched / size }, (_, at) => {
        const rows = Array.from({ length: size }, (__, row) => ({
          ...sound,
          path: `${sound.folder}/${String(at * size + row + 1)}.wav`,
        }));
        const next = at * size + size < matched ? { next: `cursor-${String(at + 1)}` } : {};
        return {
          request: { op: "sound_search", limit: size, ...(at > 0 && { after: `cursor-${String(at)}` }) },
          view: { ...step.view, sounds: { ...sounds, page: { sounds: rows, matched, ...next } } },
        };
      });
    },
    { matched: MANY, size: PAGE },
  );
  await page.getByRole("button", { name: "音を探す", exact: true }).click();
  const list = page.getByRole("listbox", { name: "見つけた音", exact: true });
  const rows = list.locator(".sound-row");
  await expect(rows.first()).toBeVisible();
  expect(await list.evaluate(({ scrollHeight }) => scrollHeight)).toBe(MANY * ROW_HEIGHT);
  expect((await rows.first().boundingBox())?.height).toBe(ROW_HEIGHT);

  // 探す欄から Tab で、絞る 3 つを通って一覧へ移り、キーで終わりまで送る。
  await expect(page.getByRole("textbox", { name: "音を名前とフォルダで探す" })).toBeFocused();
  for (const name of Object.values(FILTER_LABELS)) {
    await page.keyboard.press("Tab");
    await expect(page.getByRole("combobox", { name, exact: true })).toBeFocused();
  }
  await page.keyboard.press("Tab");
  await expect(list).toBeFocused();
  await page.keyboard.press("End");
  // 一覧の高さには端数があるので、最後の行の端の 1 px は、欠けて数えられることがある。
  const last = rows.last();
  await expect(last).toContainText(`${String(MANY)}.wav`, { timeout: 45_000 });
  await expect(last).toHaveAttribute("aria-posinset", String(MANY));
  await expect(last).toBeInViewport({ ratio: 0.95 });
  expect(await rows.count()).toBeLessThan(40);
  expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
});

test("folders that cannot be read, however many, leave room for the list", async ({ page }) => {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "sounds" });
  await page.evaluate(() => {
    const step = window.aotoStage?.documentSteps[0];
    const sounds = step !== undefined && "view" in step ? step.view.sounds : undefined;
    if (sounds === undefined) throw new Error("台本が違います");
    const problems = ["Operation not permitted (os error 1)", "No such file or directory (os error 2)", "it is a link"];
    sounds.folders = Array.from({ length: 12 }, (_, at) => ({
      path: `/Volumes/Sound ${String(at)}/A folder with quite a long name ${String(at)}`,
      state: "missing",
      problem: problems[at % 3] ?? "",
    }));
  });
  await page.getByRole("button", { name: "音を探す", exact: true }).click();
  const list = page.getByRole("listbox", { name: "見つけた音", exact: true });
  await expect(list.locator(".sound-row").first()).toBeVisible();
  expect((await list.boundingBox())?.height).toBeGreaterThan(3 * ROW_HEIGHT);
  expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
});

test("a chosen sound, its wave refused, leaves room for the list and stays in sight of the arrows", async ({
  page,
}) => {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "sounds", lenient: true });
  await page.getByRole("button", { name: "音を探す", exact: true }).click();
  const list = page.getByRole("listbox", { name: "見つけた音", exact: true });
  await expect(list.locator(".sound-row").first()).toBeVisible();
  // 探す欄の ↓ は、はじめの音へ移る。
  await page.keyboard.press("ArrowDown");
  await expect(list).toBeFocused();
  for (let at = 0; at < 5; at += 1) await page.keyboard.press("ArrowDown");
  await expect(page.locator(".found-sound")).toBeVisible();
  const chosen = list.locator("[aria-selected=true]");
  await expect(chosen).toHaveAttribute("aria-posinset", "6");
  await expect(chosen).toBeInViewport({ ratio: 0.95 });
  expect((await list.boundingBox())?.height).toBeGreaterThan(3 * ROW_HEIGHT);
  expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
});

test("the bar keeps every mark and button in reach when it has all of them at once", async ({ page }, testInfo) => {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "map_sampler_missing", lenient: true });
  const { recovery } = DIALOG_SCRIPTS.recovery.start;
  const { scan, job } = DIALOG_SCRIPTS.sounds_two_jobs.start;
  await page.evaluate(
    (more) => {
      if (window.aotoStage !== undefined) Object.assign(window.aotoStage.view, more);
    },
    { recovery, scan, job, path: `/Users/demo/Music/${"a very long folder name/".repeat(8)}song.aoto` },
  );
  // 保存の答えで、画面がいまの状態を読む。下の帯に、長い場所の入った CLI の行が出る。
  await page.getByRole("button", { name: "Save As", exact: true }).click();
  const later = page.getByRole("button", { name: "あとで", exact: true });
  if (await later.isVisible()) await later.click();
  const bar = page.getByRole("contentinfo");
  await expect(bar.locator(".recovery-mark")).toHaveCount(2);
  await expect(bar.getByRole("button")).toHaveCount(8);
  for (const control of await bar.getByRole("button").all()) await expect(control).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: testInfo.outputPath("bar.png") });
  expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
});

test("the bar of a MIDI learn and two jobs fit in the window together", async ({ page }, testInfo) => {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "sounds_two_jobs", audio: "learning" });
  const learning = page.getByRole("region", { name: "MIDI の割り当て待ち", exact: true });
  const bar = page.getByRole("contentinfo");
  await expect(bar.getByRole("group")).toHaveCount(2);
  const buttons = [...(await learning.getByRole("button").all()), ...(await bar.getByRole("button").all())];
  expect(buttons).toHaveLength(7);
  for (const control of buttons) await expect(control).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: testInfo.outputPath("learning.png") });
  expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
});
