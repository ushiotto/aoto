import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
import { slowFiles } from "./lint/slowFiles.ts";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  test: {
    restoreMocks: true,
    // 既定の作業者は「コアの数 - 1」。CI ではほかに何も動かないので、コアをすべて使う。手元では、ほかの作業に残す。
    ...(process.env["CI"] === undefined ? {} : { maxWorkers: "100%" }),
    // 手元では、ほかの仕事と並ぶと何倍も遅くなるので、上限は CI でだけ見る。
    reporters: process.env["CI"] === undefined ? ["default"] : ["default", "github-actions", slowFiles],
    projects: [
      {
        extends: true,
        test: {
          name: "screen",
          environment: "jsdom",
          setupFiles: ["src/test/setup.ts"],
          include: ["src/**/*.test.{ts,tsx}"],
          exclude: ["src/logic/**"],
        },
      },
      {
        // 計算だけのテスト。画面 (jsdom) を用意しないので速く、`document` に触ると「無い」と落ちる。
        extends: true,
        test: { name: "logic", environment: "node", include: ["src/logic/**/*.test.ts", "lint/**/*.test.ts"] },
      },
    ],
  },
});
