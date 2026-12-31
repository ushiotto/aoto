// 最小の窓で、下の欄とパンチの範囲を開いたまま、録音のいちばん長い知らせ・テイクの一覧・捨てる前の確認の、どれにも手が届くこと。
import { expect, test, type Locator } from "@playwright/test";
import { open, takeReceived } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts/index";
import type { Script } from "./stage";
import { MIN_WINDOW } from "./windows";

const whole = { ratio: 1 };

/** スクロールすれば全体が見えて、ほかの部品の下になっていない (押すところまで試して、押さない)。 */
async function expectInReach(control: Locator) {
  await control.scrollIntoViewIfNeeded();
  await expect(control).toBeInViewport(whole);
  await control.click({ trial: true });
}

test("the longest warning, the takes and the question stay in reach with every drawer open", async ({ page }) => {
  await open(page, SCRIPTS.demo, { path: null, audio: "deaf", dialogs: "takes_monitored" });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("パンチの範囲").click();
  await page.locator("main.session").focus();
  // はじめの 1 度で左上のスロット、そこから右へ 6、下へ 6 (録音先)。
  for (let step = 0; step < 13; step += 1) await page.keyboard.press(step < 7 ? "ArrowRight" : "ArrowDown");
  await expect(page.locator(".roll")).toBeVisible();
  await expect(button("Punch")).toBeVisible();

  const result = page.getByRole("region", { name: "録音の結果" });
  await expect(result.getByRole("status")).toBeInViewport(whole);
  for (const words of ["無音", "欠け 1 か所", "知らせ 3 回", "空いているスロットに入れられます"])
    await expect(result.getByRole("status")).toContainText(words);
  // モニターの帯も、いちばん長い知らせを出している。
  const monitor = page.getByRole("region", { name: "入力を聞く" });
  await expect(monitor.getByRole("status")).toBeInViewport(whole);
  await expectInReach(button("入力を聞く"));
  await expectInReach(button("録ったテイクの一覧"));
  await expectInReach(button("録音の結果を片づける"));
  await expectInReach(page.locator(".roll").getByRole("button", { name: "録音", exact: true }));
  // マス目が残っていること (録る先のスロットが見える)。
  await expect(page.locator(".clip.selected")).toBeInViewport(whole);
  expect.soft(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);

  await takeReceived(page);
  await button("録ったテイクの一覧").click();
  const list = page.getByRole("alertdialog", { name: "録ったテイク", exact: true });
  await expect(list.getByRole("listitem")).toHaveCount(3);
  for (const control of await list.getByRole("button").all()) await expectInReach(control);
  await list.getByRole("button", { name: "2026-12-24 22:30:00 · Voice › Verse を捨てる", exact: true }).click();
  const question = page.getByRole("alertdialog", { name: "このテイクを捨てますか?", exact: true });
  await expect(question.getByText("2026-12-24 22:30:00 · Voice › Verse")).toBeInViewport(whole);
  await expect(question.getByRole("button", { name: "戻る" })).toBeFocused();
  for (const control of await question.getByRole("button").all()) await expectInReach(control);
  // 開いただけでは、何も捨てない。
  expect((await takeReceived(page)).map(({ op }) => op)).toEqual(["take_list"]);
});

test("every lap of a take stays in reach in the smallest window", async ({ page }) => {
  await open(page, SCRIPTS.demo, { path: null, dialogs: "takes_laps" });
  await page.getByRole("button", { name: "録ったテイクの一覧", exact: true }).click();
  const list = page.getByRole("alertdialog", { name: "録ったテイク", exact: true });
  await list.getByRole("button", { name: "2026-12-24 21:30:00 · Voice › Verse の周", exact: true }).click();
  await expect(list.getByRole("listitem")).toHaveCount(5);
  for (const row of await list.getByRole("listitem").all()) {
    await row.scrollIntoViewIfNeeded();
    await expect(row).toBeInViewport(whole);
  }
  expect.soft(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
});

/** 帯の右に残っていてほしい幅 (px)。文字の幅は OS で違うので、ぎりぎりにはしない。 */
const SPARE = 24;

for (const opener of [null, "パンチの範囲", "メトロノームの設定"]) {
  test(`the transport row has room to spare with ${opener ?? "nothing"} open`, async ({ page }) => {
    await open(page, SCRIPTS.click_settings, { path: null, audio: "running" });
    const row = page.getByRole("region", { name: "トランスポート", exact: true });
    if (opener !== null) await row.getByRole("button", { name: opener, exact: true }).click();
    const rights = await row
      .locator("button, select, input")
      .evaluateAll((controls) => controls.map((control) => control.getBoundingClientRect().right));
    expect(Math.max(...rights)).toBeLessThanOrEqual(MIN_WINDOW.width - SPARE);
    expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
  });
}

/** 帯がいちばん混む: 16/16、1,000 小節の先、ループとパンチが入り、手で上書きした値が残っている (戻すボタンが端に出る)。 */
function fullest(): Script {
  const { steps, ...start } = SCRIPTS.envelope_by_hand;
  const last = steps.at(-1);
  if (last === undefined || "error" in last) throw new Error("台本 envelope_by_hand の最後の手が、通っていません");
  const { project, runtime, playhead } = last;
  const { transport } = project;
  const range = { enabled: true, start: 4_000, end: 4_063.99 };
  const signature = { numerator: 16, denominator: 16 };
  const crowded = { ...transport, time_signature: signature, loop: range, punch: range };
  return {
    ...start,
    steps: [],
    runtime,
    project: { ...project, transport: crowded },
    playhead: { ...playhead, beats: 4_063.99 },
  };
}

// 狭い窓だけ詰めているので、詰めなくなる境目のすぐ上がいちばん厳しい。
const WIDTHS = [MIN_WINDOW.width, 1_100, 1_200, 1_279, 1_280, 1_320];

for (const opener of [null, "パンチの範囲", "メトロノームの設定"]) {
  test(`the fullest transport row fits at every width with ${opener ?? "nothing"} open`, async ({ page }) => {
    await open(page, fullest(), { path: null });
    const row = page.getByRole("region", { name: "トランスポート", exact: true });
    if (opener !== null) await row.getByRole("button", { name: opener, exact: true }).click();
    await expect(row.getByText("1016:16:", { exact: false })).toBeVisible();
    const over: string[] = [];
    for (const width of WIDTHS) {
      await page.setViewportSize({ width, height: MIN_WINDOW.height });
      const found = await row.evaluate((bar) => {
        const parts = [...bar.children].map((part) => part.getBoundingClientRect());
        const isOver = parts.some(({ left }, at) => left < (parts[at - 1]?.right ?? 0));
        // 範囲の欄の文字が、欄に入りきっているか (#373)。
        const cut = [...bar.querySelectorAll<HTMLInputElement>(".loop-range input")]
          .filter((field) => field.scrollWidth > field.clientWidth)
          .map((field) => field.value);
        return { isOver, cut, right: Math.ceil(Math.max(...parts.map(({ right }) => right))) };
      });
      if (found.isOver || found.cut.length > 0 || found.right > width)
        over.push(`${width}px: ${JSON.stringify(found)}`);
    }
    expect(over).toEqual([]);
  });
}
