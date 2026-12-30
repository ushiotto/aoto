// 最小の窓で、下にモニターの帯が出ていても、プリセットの欄のどの部品にも手が届き、いちばん長い名前と理由が読めて、続けて当てられること。
import { expect, test } from "@playwright/test";
import { open, takeReceived } from "./app";
import { reveal } from "./listRows";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts/index";

const whole = { ratio: 1 };
const LONG = "Reese for the second drop with a very long name that does not fit in one row (v12, darker)";

/** モニターの帯がないときと、いちばん長い知らせを出しているとき。 */
const BARS = [
  { bars: 0, dialogs: "presets", audio: "running" },
  { bars: 1, dialogs: "presets_monitored", audio: "deaf" },
] as const;

for (const { bars, dialogs, audio } of BARS)
  test(`every preset, its reason and the question stay in reach in the smallest window over ${bars} bars`, async ({
    page,
  }) => {
    await open(page, SCRIPTS.demo, { path: null, audio, dialogs });
    await expect(page.getByRole("region", { name: "入力を聞く", exact: true })).toHaveCount(bars);
    const button = (name: string) => page.getByRole("button", { name, exact: true });
    await button("Master のデバイスチェーン").click();
    await button("Master のチェーンのプリセット").click();
    const panel = page.getByRole("region", { name: "プリセット", exact: true });
    await expect(panel.getByRole("textbox", { name: "プリセットを名前で探す" })).toBeFocused();
    const rows = panel.locator(".preset-row");
    await expect(rows.first()).toBeVisible();
    const list = panel.locator(".preset-list");
    // 理由は、行の中に全部見える (はみ出して切れない)。
    await reveal(list, panel.locator(".preset-why"));
    for (const why of await panel.locator(".preset-why").all()) {
      await why.scrollIntoViewIfNeeded();
      await expect(why).toBeInViewport(whole);
      expect(await why.evaluate((text) => text.scrollHeight - text.clientHeight)).toBeLessThanOrEqual(0);
    }
    // まとまりの見出しも、切れない。
    const headings = panel.locator(".preset-heading");
    await reveal(list, headings);
    await expect(headings.first()).toBeVisible();
    for (const heading of await headings.all())
      expect(await heading.evaluate((text) => text.scrollWidth - text.clientWidth)).toBeLessThanOrEqual(0);
    const remove = button(`${LONG} を消す`);
    await reveal(list, remove);
    await expect(remove).toBeInViewport(whole);
    await takeReceived(page);
    await remove.click();
    const question = page.getByRole("alertdialog", { name: "このプリセットを消しますか?", exact: true });
    await expect(question.getByText(LONG)).toBeInViewport(whole);
    await expect(question.getByRole("button", { name: "戻る" })).toBeFocused();
    for (const control of await question.getByRole("button").all()) await expect(control).toBeInViewport(whole);
    // うしろの一覧は、触れない。マス目は、残っている。
    await expect(panel.locator(".preset-list")).toHaveAttribute("inert", "");
    await expect(page.locator(".clip").first()).toBeInViewport(whole);
    expect(await takeReceived(page)).toEqual([]);
    expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
  });
