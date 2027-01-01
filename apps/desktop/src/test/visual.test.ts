// 画面のスクリーンショット (visual/) が、決まった環境で撮られること。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { DEFAULT_WINDOW, MIN_WINDOW, WIDE_WINDOW } from "../../visual/windows";
import { WIDE_FROM } from "../logic/sides";
import { listSources, SRC } from "./sources";

const read = (path: string) => readFileSync(join(SRC, "..", path), "utf8");

const pinned = /"@playwright\/test": "(?<version>[^"]+)"/u.exec(read("package.json"))?.groups?.["version"];
const image = /container: mcr\.microsoft\.com\/playwright:v(?<version>[\d.]+)-/u.exec(
  read("../../.github/workflows/ci.yml"),
)?.groups?.["version"];

test("CI takes the screenshots with the browser that package.json pins", () => {
  expect(
    pinned,
    "apps/desktop/package.json の @playwright/test は、版を 1 つに決めて書いてください (^ や ~ を付けない)。ブラウザの版が変わると、文字の描き方が変わって基準の画像と合わなくなります。",
  ).toMatch(/^\d+\.\d+\.\d+$/u);
  expect(
    image,
    "CI の visual ジョブのコンテナ (.github/workflows/ci.yml の `container: mcr.microsoft.com/playwright:v<版>-noble`) を、apps/desktop/package.json の @playwright/test と同じ版にしてください。版を上げたあとは scripts/update-visual.sh --from-ci で基準の画像も撮り直します。",
  ).toBe(pinned);
});

test("the screenshots are taken at the app window's default and minimum size", () => {
  const config: unknown = JSON.parse(read("src-tauri/tauri.conf.json"));
  expect(
    config,
    "スクリーンショットを撮る窓の大きさ (apps/desktop/visual/windows.ts の DEFAULT_WINDOW / MIN_WINDOW) を、アプリの窓の設定 (src-tauri/tauri.conf.json の width / height / minWidth / minHeight) と同じにしてください。最小の大きさを変えたら、その大きさで scripts/check.sh visual (配置の検査 visual/layoutGuard.ts) が通ることを確かめます。",
  ).toMatchObject({
    app: {
      windows: [
        {
          width: DEFAULT_WINDOW.width,
          height: DEFAULT_WINDOW.height,
          minWidth: MIN_WINDOW.width,
          minHeight: MIN_WINDOW.height,
        },
      ],
    },
  });
});

test("only the wide window shows both panes, and the width is written in one place", () => {
  expect(WIDE_WINDOW.width).toBeGreaterThanOrEqual(WIDE_FROM);
  expect(DEFAULT_WINDOW.width).toBeLessThan(WIDE_FROM);
  const number = new RegExp(String.raw`\b${String(WIDE_FROM)}(?:px)?\b`, "u");
  const written = listSources()
    .filter((path) => /\.(?:tsx?|css)$/u.test(path))
    .filter((path) => number.test(read(`src/${path}`)));
  expect(written, "右の欄を並べる幅は、src/logic/sides.ts の WIDE_FROM だけに書いてください。").toEqual([
    "logic/sides.ts",
  ]);
});

test("every picture of the tour is taken only after the guards have spoken, and none of them stops at the picture", () => {
  const tour = read("visual/tour.spec.ts");
  const compared = tour.indexOf(").toHaveScreenshot(");
  expect(compared).toBeGreaterThan(0);
  for (const guard of ["designProblems", "layoutProblems", "hiddenParts"])
    expect(
      new RegExp(String.raw`expect\.soft\(await ${guard}\(`, "u").exec(tour.slice(0, compared)),
      `visual/tour.spec.ts では、${guard} を、画像を比べる前に expect.soft で確かめてください。画像が違うか、まだないと、そこでテストが終わり、見つけたことが出ません。`,
    ).not.toBeNull();
});
