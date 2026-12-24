// 画面のスクリーンショット (visual/) が、決まった環境で撮られること。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { SRC } from "./sources";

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
    "CI の frontend ジョブのコンテナ (.github/workflows/ci.yml の `container: mcr.microsoft.com/playwright:v<版>-noble`) を、apps/desktop/package.json の @playwright/test と同じ版にしてください。版を上げたあとは scripts/update-visual.sh --from-ci で基準の画像も撮り直します。",
  ).toBe(pinned);
});
