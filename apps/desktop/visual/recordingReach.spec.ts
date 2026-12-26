// 最小の窓で、下の欄とパンチの範囲を開いたまま、録音のいちばん長い知らせ・テイクの一覧・捨てる前の確認の、どれにも手が届くこと。
import { expect, test, type Locator } from "@playwright/test";
import { open, takeReceived } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts/index";

const whole = { ratio: 1 };

/** スクロールすれば全体が見えて、ほかの部品の下になっていない (押すところまで試して、押さない)。 */
async function expectInReach(control: Locator) {
  await control.scrollIntoViewIfNeeded();
  await expect(control).toBeInViewport(whole);
  await control.click({ trial: true });
}

test("the longest warning, the takes and the question stay in reach with every drawer open", async ({ page }) => {
  await open(page, SCRIPTS.demo, { path: null, audio: "running", dialogs: "takes" });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("パンチの範囲").click();
  await page.locator("main.session").focus();
  for (const arrow of ["ArrowRight", ...Array<string>(6).fill("ArrowRight"), ...Array<string>(6).fill("ArrowDown")])
    await page.keyboard.press(arrow);
  await expect(page.locator(".roll")).toBeVisible();
  await expect(button("Punch")).toBeVisible();

  const result = page.getByRole("region", { name: "録音の結果" });
  await expect(result.getByRole("status")).toBeInViewport(whole);
  for (const words of ["無音", "欠け 1 か所", "知らせ 3 回", "空いているスロットに入れられます"])
    await expect(result.getByRole("status")).toContainText(words);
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
