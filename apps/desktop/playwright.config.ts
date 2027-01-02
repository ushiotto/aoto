// 画面のスクリーンショットと、動いている画面に対する検査 (visual/)。`npm run visual` が読む。
import { defineConfig } from "@playwright/test";
import { SAME_PICTURE } from "./visual/pictureRule";
import { SHOWS } from "./visual/shown";
import { DEFAULT_WINDOW, MIN_WINDOW, WIDE, WIDE_WINDOW } from "./visual/windows";

/**
 * 画像を基準 (visual/baseline) と比べるのは Linux (CI の Playwright コンテナ) だけ。
 * 文字の描き方が OS ごとに違うので、ほかの OS では画像を作るだけで、比べない (visual/out に出る)。
 */
export const COMPARES_IMAGES = process.platform === "linux";

const ONLY_WIDE = new RegExp(WIDE, "u");

export default defineConfig({
  testDir: "visual",
  // 機能地図の調査の組を、画面の部品を数えて決める。テストを読み込む前に動く。画像に写るものを調べるだけのとき (visual/shown.ts) は、要らない。
  ...(SHOWS ? {} : { globalSetup: "./visual/mapPlan.ts" }),
  outputDir: "visual/test-results",
  snapshotPathTemplate: "visual/baseline/{arg}{ext}",
  fullyParallel: true,
  forbidOnly: true,
  // 機能地図の調査は、ほとんどが画面の 1 コマを待つ時間なので、CI ではコアをすべて使う (既定は半分)。手元では、ほかの作業に残す。
  ...(process.env["CI"] === undefined ? {} : { workers: "100%" }),
  retries: 0,
  timeout: 15_000,
  reporter: [
    ["list"],
    ["html", { open: "never", outputFolder: "visual/report" }],
    // いちばん最後に。
    ["./visual/besidesPictures.ts"],
  ],
  ignoreSnapshots: !COMPARES_IMAGES,
  expect: { toHaveScreenshot: { ...SAME_PICTURE, animations: "disabled", caret: "hide" } },
  use: { browserName: "chromium", deviceScaleFactor: 1, colorScheme: "light", locale: "ja-JP", timezoneId: "UTC" },
  projects: [
    // アプリの窓の既定の大きさと最小の大きさ (visual/windows.ts)。
    { name: "laptop", testMatch: "tour.spec.ts", grepInvert: ONLY_WIDE, use: { viewport: DEFAULT_WINDOW } },
    {
      name: "small",
      grepInvert: ONLY_WIDE,
      testMatch: [
        "tour.spec.ts",
        "fold.spec.ts",
        "opening.spec.ts",
        "recordingReach.spec.ts",
        "exportReach.spec.ts",
        "sliceReach.spec.ts",
        "dragReach.spec.ts",
        "presetReach.spec.ts",
        "soundReach.spec.ts",
        "laneReach.spec.ts",
        "songReach.spec.ts",
        "songOverview.spec.ts",
        "songHand.spec.ts",
        "scenePut.spec.ts",
        "trackReach.spec.ts",
        "panelReach.spec.ts",
        "panelScroll.spec.ts",
      ],
      use: { viewport: MIN_WINDOW },
    },
    // 右の欄が 2 つ並ぶ広さ。少しの状態だけ。
    {
      name: "wide",
      testMatch: ["tour.spec.ts", "wideReach.spec.ts"],
      grep: ONLY_WIDE,
      use: { viewport: WIDE_WINDOW },
    },
    // 機能地図: 部品の調査 (組ごとに独立) がすべて終わってから、結果を 1 つの表にして比べる。
    { name: "map-survey", testMatch: "mapSurvey.spec.ts", use: { viewport: DEFAULT_WINDOW } },
    {
      name: "map",
      testMatch: "featureMap.spec.ts",
      use: { viewport: DEFAULT_WINDOW },
      dependencies: ["map-survey"],
    },
  ],
});
