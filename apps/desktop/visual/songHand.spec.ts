// 曲の画面の手つきのうち、本物のブラウザでだけ分かること: ⌥ を押しながらの Enter と、目盛りを実際に引くこと。
import { expect, test, type Page } from "@playwright/test";
import { open, takeReceived } from "./app";
import { carryPlacement } from "./songActs";
import { SCRIPTS } from "./scripts";
import type { Script } from "./stage";

const commands = async (page: Page) =>
  (await takeReceived(page)).flatMap((request) => (request.op === "dispatch" ? [request.command] : []));

async function openSong(page: Page, script: Script = SCRIPTS.song) {
  await open(page, script, { lenient: true });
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

/** 選んだ配置が、行の並ぶところの中に、見える幅で出ているか。 */
async function expectChosenSeen(page: Page) {
  const chosen = page.locator(".song-chosen");
  await expect(chosen).toHaveCount(1);
  const [own, rows, top] = await Promise.all(
    [chosen, page.locator(".song-rows"), page.locator(".song-top")].map((one) => one.boundingBox()),
  );
  if (!own || !rows || !top) throw new Error("曲の画面が、描かれていません");
  expect(own.y).toBeGreaterThanOrEqual(top.y + top.height);
  expect(own.y + own.height).toBeLessThanOrEqual(rows.y + rows.height);
  expect(own.x + own.width).toBeGreaterThan(rows.x);
  expect(own.width).toBeGreaterThan(20);
}

test("a placement too narrow to press is zoomed to when the keys choose it", async ({ page }) => {
  await openSong(page, SCRIPTS.song_long);
  await page.locator("main.song").focus();
  await page.keyboard.press("ArrowDown");
  // 隙間なく並んだ 200 個の行。
  await page.keyboard.press("ArrowDown");
  await expectChosenSeen(page);
  await page.keyboard.press("ArrowRight");
  await expectChosenSeen(page);
});

test("the row of the chosen placement is not left under the panel that opens", async ({ page }) => {
  // 配置のあるトラックを、下に並べる。小さい窓で欄が開くと、行は 4 本ほどしか見えない。
  const { project } = SCRIPTS.song;
  await page.setViewportSize({ width: 1000, height: 540 });
  await openSong(page, { ...SCRIPTS.song, project: { ...project, tracks: project.tracks.toReversed() } });
  await page.locator("main.song").focus();
  for (const _ of Array.from({ length: 4 })) await page.keyboard.press("ArrowDown");
  await expect(page.locator(".roll-place strong")).toContainText("Kick");
  await expectChosenSeen(page);
  // 押して選んだときも。
  await page.keyboard.press("Escape");
  await page.locator(".song-name", { hasText: "Kick" }).last().click();
  await expectChosenSeen(page);
});

/** はじめの Kick を、ちょうど 3 小節うしろへ。 */
const KICK = { move: "Kick Intro", by: 3 / 16, rows: 0 };

test("a dragged placement shows what it will cut, and moves on release without being opened", async ({ page }) => {
  await openSong(page);
  await carryPlacement(page, KICK);
  await expect(page.locator(".song-lost")).toHaveCount(1);
  await expect(page.locator(".song-told")).toHaveText("2 つを切る");
  expect(await commands(page)).toEqual([]);
  await page.mouse.up();
  expect(await commands(page)).toMatchObject([{ type: "arrange_move", start: 12, to_track: null }]);
  await expect(page.locator(".song-landing")).toHaveCount(0);
  await expect(page.locator(".roll-place strong")).toHaveCount(0);
});

test("the words of a drag stay in sight on the lowest row", async ({ page }) => {
  const { project } = SCRIPTS.song;
  // 曲の無いトラックを、Kick の上に並べる。
  const plain = project.tracks.filter(({ role, song }) => role === "track" && song === undefined).slice(0, 1);
  const empty = plain.flatMap((track) =>
    Array.from({ length: 20 }, (_, at) => Object.assign({ ...track }, { id: 900 + at, name: `More ${at}` })),
  );
  expect(empty).toHaveLength(20);
  await openSong(page, { ...SCRIPTS.song, project: { ...project, tracks: [...empty, ...project.tracks.slice(0, 1)] } });
  const rows = page.locator(".song-rows");
  await rows.evaluate((box) => {
    box.scrollTop = box.scrollHeight;
  });
  await carryPlacement(page, KICK);
  const [told, box] = await Promise.all([page.locator(".song-told"), rows].map((one) => one.boundingBox()));
  if (!told || !box) throw new Error("言葉が出ていません");
  expect(told.y + told.height).toBeLessThanOrEqual(box.y + box.height);
  await page.keyboard.press("Escape");
  await page.mouse.up();
  expect(await commands(page)).toEqual([]);
});

test("the edge of a placement shows that it can be pulled, and is trimmed on release", async ({ page }) => {
  await openSong(page);
  const own = page.locator(".song-name", { hasText: "Sub" }).first();
  const box = await own.boundingBox();
  if (!box) throw new Error("曲の配置がありません");
  const y = box.y + box.height / 2;
  const cursorAt = (x: number) =>
    own.evaluate((name, inside) => getComputedStyle(name, inside ? "::before" : null).cursor, x < 5);
  expect([await cursorAt(2), await cursorAt(50)]).toEqual(["ew-resize", "default"]);
  await page.mouse.move(box.x + 2, y);
  await page.mouse.down();
  // 5 小節めの頭から、2 小節ぶん左へ。
  await page.mouse.move(box.x + 2 - box.width / 2, y, { steps: 4 });
  await expect(page.locator(".song-landing")).toHaveCount(1);
  await page.mouse.up();
  expect(await commands(page)).toMatchObject([{ type: "arrange_trim", start: 8, end: 32 }]);
});
