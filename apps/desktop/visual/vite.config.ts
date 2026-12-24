// スクリーンショット用のビルド (visual/dist)。アプリに入るビルド (../vite.config.ts → dist) とは別物。
// 本物の画面 (src/main.tsx) をそのまま使い、違いは 1 つだけ: Tauri との境界 (src/api.ts) を、台本どおりに答える偽物
// (visual/fakeApi.ts) に差し替える。フォントは、アプリが同梱しているもの (src/styles.css の @font-face) がそのまま使われる。
import { join } from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

const REAL_API = join(import.meta.dirname, "../src/api.ts");
const FAKE_API = join(import.meta.dirname, "fakeApi.ts");

const fakeApi: Plugin = {
  name: "aoto-fake-api",
  enforce: "pre",
  async resolveId(source, importer, options) {
    const resolved = await this.resolve(source, importer, { ...options, skipSelf: true });
    return resolved?.id === REAL_API ? FAKE_API : null;
  },
};

export default defineConfig({
  root: import.meta.dirname,
  plugins: [fakeApi, react()],
  clearScreen: false,
  // コンポーネントの名前を残す (docs/feature-map.md の「コンポーネント」の列は、動いている画面から読み取る)。
  build: { outDir: "dist", emptyOutDir: true, minify: false },
});
