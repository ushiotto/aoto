// 画面の画像を 1 枚残す (visual/out/)。scripts/update-visual.sh --from-ci で、CI の残したものが基準になる。
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { SHOWS, writeShown } from "./shown";

const OUT = join(import.meta.dirname, "out");

/** 2 コマ待つ。操作のすぐあとの 1 コマには、前のコマの跡 (広がった曲の下の端に、フォーカスの枠) が残ることがある。 */
export const painted = (page: Page) =>
  page.evaluate(
    () =>
      new Promise((resolve) => {
        // oxlint-disable-next-line no-restricted-globals -- 調べるページの中で 1 度だけ待つ。片づけるものはない
        requestAnimationFrame(() => {
          // oxlint-disable-next-line no-restricted-globals -- 同じ
          requestAnimationFrame(resolve);
        });
      }),
  );

/** いまの状態を描き終わってから、`folder` (画面の大きさの名前) に `image` を残す。 */
export async function takePicture(page: Page, folder: string, image: string) {
  await painted(page);
  await page.screenshot({ path: join(OUT, folder, image), animations: "disabled", caret: "hide" });
  if (SHOWS) await writeShown(page, join(OUT, folder, image));
}
