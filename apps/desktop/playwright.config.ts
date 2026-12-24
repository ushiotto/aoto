// 画面のスクリーンショットと、動いている画面に対する検査 (visual/)。`npm run visual` が読む。
import { defineConfig } from "@playwright/test";

/**
 * 画像を基準 (visual/baseline) と比べるのは Linux (CI の Playwright コンテナ) だけ。
 * 文字の描き方が OS ごとに違うので、ほかの OS では画像を作るだけで、比べない (visual/out に出る)。
 */
export const COMPARES_IMAGES = process.platform === "linux";

const tour = { testMatch: "tour.spec.ts" };

export default defineConfig({
  testDir: "visual",
  outputDir: "visual/test-results",
  snapshotPathTemplate: "visual/baseline/{arg}{ext}",
  fullyParallel: true,
  forbidOnly: true,
  retries: 0,
  timeout: 15_000,
  reporter: [["list"], ["html", { open: "never", outputFolder: "visual/report" }]],
  ignoreSnapshots: !COMPARES_IMAGES,
  // 同じコンテナなら描いた結果は 1 画素まで同じになるので、許すのは色のごく小さな揺れ (threshold) だけ。
  // パレットの色を少し変えただけでも落ちる。
  expect: { toHaveScreenshot: { threshold: 0.01, maxDiffPixels: 0, animations: "disabled", caret: "hide" } },
  use: { browserName: "chromium", deviceScaleFactor: 1, colorScheme: "light", locale: "ja-JP", timezoneId: "UTC" },
  projects: [
    // アプリの窓の既定の大きさと最小の大きさ (src-tauri/tauri.conf.json)。
    { name: "laptop", ...tour, use: { viewport: { width: 1440, height: 900 } } },
    { name: "small", ...tour, use: { viewport: { width: 1000, height: 640 } } },
    { name: "map", testMatch: "featureMap.spec.ts", use: { viewport: { width: 1440, height: 900 } } },
  ],
});
