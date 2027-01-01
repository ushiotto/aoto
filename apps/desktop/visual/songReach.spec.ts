// 曲の画面: 行を下までスクロールしても、目盛りの行と再生位置の線が、見えているところの全体に残る。
import { expect, test, type Page } from "@playwright/test";
import { open } from "./app";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { SCRIPTS } from "./scripts";

test("the ruler and the playhead stay over the last rows of a long list", async ({ page }) => {
  await open(page, SCRIPTS.grid_32x32);
  await page.getByRole("button", { name: "Song", exact: true }).click();
  const rows = page.locator(".song-rows");
  const boxes = async () => {
    const [stage, head, top] = await Promise.all(
      [".song-rows", ".song-playhead", ".song-top"].map((part) => page.locator(part).boundingBox()),
    );
    if (!stage || !head || !top) throw new Error("曲の画面の部品が、描かれていません");
    return { above: head.y - stage.y, below: stage.y + stage.height - head.y - head.height, top: top.y - stage.y };
  };
  const before = await boxes();
  // 目盛りの上の 3 px は、続きがあることを示す縁。
  expect(before).toEqual({ above: 0, below: 0, top: 3 });
  await rows.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await expect(page.getByTitle("Track 32", { exact: true })).toBeVisible();
  expect(await boxes()).toEqual(before);
});

test("each page is where it was after a look at the other", async ({ page }) => {
  await open(page, SCRIPTS.grid_32x32);
  const show = (name: string) => page.getByRole("button", { name, exact: true }).click();
  const place = (box: string) => page.locator(box).evaluate((element) => [element.scrollLeft, element.scrollTop]);
  const toEnd = (box: string) =>
    page.locator(box).evaluate((element) => {
      element.scrollTo(element.scrollWidth, element.scrollHeight);
    });
  await toEnd("main.session");
  const grid = await place("main.session");
  expect(Math.min(...grid)).toBeGreaterThan(0);
  await show("Song");
  await toEnd(".song-rows");
  const rows = await place(".song-rows");
  expect(rows[1]).toBeGreaterThan(0);
  await show("Session");
  expect(await place("main.session")).toEqual(grid);
  await show("Song");
  expect(await place(".song-rows")).toEqual(rows);
  await expect(page.getByTitle("Track 32", { exact: true })).toBeVisible();
});

/** 曲の画面の目盛りと、その上の部品。 */
async function rulerParts(page: Page) {
  await open(page, SCRIPTS.song_long);
  await page.getByRole("button", { name: "Song", exact: true }).click();
  const ruler = page.locator(".song-ruler.halved");
  await expect(ruler).toHaveCount(1);
  return { ruler, signatures: ruler.locator(".song-flag:not(.tempo-flag)"), tempos: ruler.locator(".tempo-flag") };
}

test("in a halved ruler every pixel of a flag is its own, and the loop is pressed between the flags", async ({
  page,
}) => {
  const { signatures, tempos } = await rulerParts(page);
  for (const flags of [signatures, tempos]) {
    const missed = await flags.evaluateAll((all) =>
      all.flatMap((own) => {
        const { left, right, top, bottom } = own.getBoundingClientRect();
        const rows = Array.from({ length: Math.floor(bottom - top) }, (_, row) => top + row + 0.5);
        return rows
          .filter(
            (y) => document.elementFromPoint((left + Math.min(right, left + 8)) / 2, y)?.closest("button") !== own,
          )
          .map((y) => `${own.ariaLabel}: ${y - top}`);
      }),
    );
    expect(missed).toEqual([]);
    const heights = await flags.evaluateAll((all) => all.map((own) => own.getBoundingClientRect().height));
    expect(Math.min(...heights)).toBeGreaterThanOrEqual(12);
  }
});

test("the texts of a halved ruler are whole, as large as elsewhere, and never on each other", async ({ page }) => {
  const { ruler } = await rulerParts(page);
  const texts = await ruler.locator(".song-bar, .song-flag").evaluateAll((all) =>
    all
      .filter((own) => own.textContent !== "")
      .map((own) => {
        const range = document.createRange();
        range.selectNodeContents(own);
        const { left, right, top, bottom } = range.getBoundingClientRect();
        const size = Number(getComputedStyle(own).fontSize.replace("px", ""));
        return { text: own.textContent, size, left, right, top, bottom };
      }),
  );
  expect(texts.length).toBeGreaterThan(4);
  expect(Math.min(...texts.map(({ size }) => size))).toBeGreaterThanOrEqual(11);
  const box = await ruler.boundingBox();
  // 字の枠は、字そのものより 1 px ほど高い。
  const [above, below] = [(box?.y ?? 0) - 1, (box?.y ?? 0) + (box?.height ?? 0) + 1];
  const cut = texts.filter(({ top, bottom }) => top < above || bottom > below);
  expect(cut).toEqual([]);
  const touching = texts.flatMap((a, at) =>
    // 字の枠の上下は、字そのものより 1 px ずつ高い。
    texts
      .slice(at + 1)
      .filter((b) => a.left < b.right && b.left < a.right && a.top + 2 < b.bottom && b.top + 2 < a.bottom)
      .map((b) => `${a.text} / ${b.text}`),
  );
  expect(touching).toEqual([]);
});

test("a long song beside an open pane, 1000 px wide, keeps the rules of the layout", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 779 });
  const { tempos } = await rulerParts(page);
  await page.getByRole("button", { name: "音を探す", exact: true }).click();
  // 狭くなって、旗が 1 つ減る: 次の旗の下になるものは、描かない。
  await expect(tempos).toHaveCount(2);
  expect(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
});

test("the tools beside the ruler fit in their column", async ({ page }) => {
  await rulerParts(page);
  const [inner, outer] = await page.locator(".song-zoom").evaluate((own) => [own.scrollWidth, own.clientWidth]);
  expect(inner).toBeLessThanOrEqual(outer);
});

test("the top bar has room for the tempo that sounds now", async ({ page }) => {
  const { playhead } = SCRIPTS.song_long;
  await open(page, { ...SCRIPTS.song_long, playhead: { ...playhead, beats: 300 } });
  await expect(page.locator(".tempo")).toHaveText(/曲の頭174\.00BPM.*いま 92\.5$/u);
  // 開いているファイルの名前も、つぶさない。
  for (const part of ["header.bar", ".file .fit"]) {
    const [inner, outer] = await page.locator(part).evaluate((own) => [own.scrollWidth, own.clientWidth]);
    expect(inner, part).toBeLessThanOrEqual(outer);
  }
});
