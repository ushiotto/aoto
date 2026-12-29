// 最小の窓で、書き出しと、ほかの仕事と、下の帯の断りが同時に出ていても、2 つの帯のボタンのどれにも手が届き、断りも読めること。
import { expect, test } from "@playwright/test";
import type { Job } from "../src/types";
import { open, pressAll } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts/index";
import { MIN_WINDOW } from "./windows";

const GIB = 1024 ** 3;
const running = (id: string, kind: Job["kind"]): Job => ({
  id: `00000000000000c1.${id}`,
  kind,
  state: "running",
  done_bytes: 2.9 * GIB,
  total_bytes: 3.9 * GIB,
});
const WRITING = { export: running("1", "export") };

for (const { what, jobs } of [
  { what: "an export", jobs: WRITING },
  {
    what: "an export, an import and a scan",
    jobs: { ...WRITING, job: running("2", "import"), scan: running("3", "scan") },
  },
]) {
  test(`with ${what} running and unprotected edits, every button of the bottom bar stays in reach`, async ({
    page,
  }) => {
    await open(page, SCRIPTS.demo, { dialogs: "degraded", jobs });
    await pressAll(page, ["あとで"]);
    const bar = page.getByRole("contentinfo");
    const buttons = await bar.getByRole("button").all();
    // 右端の 4 つと、残っている作業のしるしと、書き出しのほかの仕事の「やめる」。
    expect(buttons.length).toBe(4 + Object.keys(jobs).length);
    for (const button of buttons) {
      await expect(button).toBeInViewport({ ratio: 1 });
      await button.click({ trial: true });
    }
    await expect(bar.getByRole("button", { name: "音を書き出す", exact: true })).toBeVisible();
    const writing = page.getByRole("region", { name: "音の書き出し", exact: true });
    await expect(writing.getByText("音の書き出し 74% (2969 / 3993 MiB)")).toBeInViewport({ ratio: 1 });
    await writing.getByRole("button", { name: "やめる" }).click({ trial: true });
    const right = await bar.evaluate((element) => element.scrollWidth);
    expect(right).toBeLessThanOrEqual(MIN_WINDOW.width);
    const notice = await bar.locator(".guard").boundingBox();
    expect(notice?.width ?? 0).toBeGreaterThan(80);
    expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
  });
}
