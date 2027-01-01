// スクリーンショットを撮る窓の大きさ。playwright.config.ts が読む。
// アプリの窓の設定 (src-tauri/tauri.conf.json) と同じであることは src/test/visual.test.ts が確かめる。

/** アプリを開いたときの窓の大きさ。 */
export const DEFAULT_WINDOW = { width: 1440, height: 900 };

/**
 * 対応する最小の窓の大きさ。これより小さくはできない (tauri.conf.json の minWidth / minHeight)。
 * この大きさで、どの状態でも配置が崩れないことを visual/layoutGuard.ts が確かめる。
 */
export const MIN_WINDOW = { width: 1000, height: 640 };

/**
 * 右の欄が 2 つ並ぶ、広い窓の大きさ (src/logic/sides.ts の `WIDE_FROM` より広い)。撮るのは、並ぶことを見る状態 (visual/shots.ts の
 * `wide`) だけ。並びはじめる、いちばん狭い幅は visual/wideReach.spec.ts が確かめる。
 */
export const WIDE_WINDOW = { width: 1728, height: 1117 };
/** その大きさでだけ動く検査の印。 */
export const WIDE = "@wide";
/** その状態を撮る窓の大きさの印。 */
export const tagOf = ({ wide }: { wide?: true }) => (wide ? { tag: WIDE } : {});
