// エンジンが作った、サンプラーの鳴らす区間の答えの表。画面の式の答え合わせだけに使い、アプリには入れない。
import type { SAMPLE_REGIONS } from "../bindings/SAMPLE_REGIONS";

export { SAMPLE_REGIONS } from "../bindings/SAMPLE_REGIONS";

/** つなぎ方を、画面の式の答えと比べる形にする: 音量を下げてつなぐか、重ねる長さ (フレーム) か。 */
export const joinOf = (join: (typeof SAMPLE_REGIONS)[number]["join"]) => ({
  dipped: join === "dip",
  overlap: typeof join === "number" ? join : null,
});
