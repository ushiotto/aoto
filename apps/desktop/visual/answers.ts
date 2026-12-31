// 台本の 1 手への答えが、下の帯に出ていること。
import { expect, type Locator } from "@playwright/test";
import type { Step } from "./stage";

/** 断りは、画面の文で出る。アプリの英語の文は、ポインターを重ねると読める。 */
export async function expectAnswer(status: Locator, step: Step): Promise<void> {
  const result = status.locator("span.result");
  if (!("error" in step)) {
    await expect(result).toHaveText("ok");
    return;
  }
  await expect(result.and(status.getByTitle(step.error))).toBeVisible();
  await expect(result).not.toContainText(step.error);
}
