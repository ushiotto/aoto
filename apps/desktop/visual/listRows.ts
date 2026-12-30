// 見えているところの行だけを描く一覧 (src/hooks/useRowWindow.ts) の中の部品へ、送って着く。
import { expect, type Locator, type Page } from "@playwright/test";
import { painted } from "./picture";

/** `list` を `by` 枠ぶん送る (`null` なら頭へ)。送った先の行が描かれるまで待つ: 待たないと、もうすぐ消える行を見つける。 */
async function scroll(list: Locator, by: number | null): Promise<void> {
  await list.evaluate((box, pages) => {
    box.scrollTop = pages === null ? 0 : box.scrollTop + box.clientHeight * pages;
  }, by);
  await painted(list.page());
}

/** `list` を頭から送り、`part` を描かせて、真ん中に置く。どこから送っても、着く場所は同じ (画像が変わらない)。 */
export async function reveal(list: Locator, part: Locator): Promise<void> {
  await scroll(list, null);
  await expect
    .poll(
      async () => {
        if ((await part.count()) === 0) await scroll(list, 0.5);
        return part.count();
      },
      { intervals: [0], timeout: 10_000 },
    )
    .toBeGreaterThan(0);
  await part.first().evaluate((own) => {
    own.scrollIntoView({ block: "center" });
  });
  await scroll(list, 0);
}

/** プリセットの一覧の、名前が `name` のボタンを押す。 */
export async function pressPreset(page: Page, name: string): Promise<void> {
  const list = page.locator(".preset-list");
  const button = list.getByRole("button", { name, exact: true });
  await expect(list.getByRole("button").first()).toBeVisible();
  // もう描かれていれば、送らない: 画像の中の一覧を動かさない。
  if ((await button.count()) === 0) await reveal(list, button);
  await button.click();
}
