// スクリーンショットを撮る窓の大きさ。playwright.config.ts が読む。
// アプリの窓の設定 (src-tauri/tauri.conf.json) と同じであることは src/test/visual.test.ts が確かめる。

/** アプリを開いたときの窓の大きさ。 */
export const DEFAULT_WINDOW = { width: 1440, height: 900 };

/**
 * 対応する最小の窓の大きさ。これより小さくはできない (tauri.conf.json の minWidth / minHeight)。
 * この大きさで、どの状態でも配置が崩れないことを visual/layoutGuard.ts が確かめる。
 */
export const MIN_WINDOW = { width: 1000, height: 640 };
