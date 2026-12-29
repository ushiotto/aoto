// 曲の画面の手つきのうち、本物のブラウザでだけ分かること: ⌥ を押しながらの Enter と、目盛りを実際に引くこと。
import { expect, test, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { SCRIPTS } from "./scripts";

const commands = async (page: Page) =>
  (await takeReceived(page)).flatMap((request) => (request.op === "dispatch" ? [request.command] : []));

async function openSong(page: Page) {
  await open(page, SCRIPTS.song, { lenient: true });
  await page.getByRole("button", { name: "Song", exact: true }).click();
  await takeReceived(page);
}

test("Option with a click or with Enter returns a track at once", async ({ page }) => {
  await openSong(page);
  const back = page.getByRole("button", { name: "Pad を曲に戻す" });
  await back.click({ modifiers: ["Alt"] });
  await back.focus();
  await page.keyboard.press("Alt+Enter");
  await page.keyboard.press("Enter");
  expect((await commands(page)).map((command) => ("now" in command ? command.now : command.type))).toEqual([
    true,
    true,
    false,
  ]);
});

test("a press on the ruler seeks and a pull sets the loop, on the lines drawn", async ({ page }) => {
  await openSong(page);
  const box = await page.locator(".song-ruler").boundingBox();
  if (box === null) throw new Error("目盛りが、描かれていません");
  // 曲は 16 小節 = 64 拍。
  const at = (beat: number) => [box.x + (box.width * beat) / 64, box.y + 15] as const;
  await page.mouse.click(...at(40.5));
  await page.mouse.move(...at(43.5));
  await page.mouse.down();
  await page.mouse.move(...at(56.5), { steps: 3 });
  await expect(page.locator(".song-ruler.pulling")).toBeVisible();
  await page.mouse.up();
  expect(await commands(page)).toEqual([
    { type: "transport_seek", position: 40 },
    { type: "loop_set", start: 44, end: 56 },
  ]);
});

for (const name of ["Pad を曲に戻す", "すべてのトラックを曲に戻す"])
  test(`once "${name}" can no longer be pressed, the focus is on the song and its keys work`, async ({ page }) => {
    await openSong(page);
    const back = page.getByRole("button", { name });
    await back.focus();
    // 次の答えでは、どのトラックも曲に戻っている。
    await page.evaluate(() => {
      const stage = window.aotoStage;
      if (stage !== undefined) stage.view.playhead = { ...stage.view.playhead, sources: [] };
    });
    await page.keyboard.press("Enter");
    await expect(page.locator("main.song")).toBeFocused();
    await page.keyboard.press(".");
    expect((await commands(page)).map(({ type }) => type)).toEqual(["arrange_return", "transport_seek"]);
  });
