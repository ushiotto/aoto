// 鳴らしながら測ったマスターの大きさ (アプリの `meters.loudness`) の言い方と、測り直す依頼。React にも Tauri にも依存しない。
import type { LiveLoudness } from "../types";
import type { OutsideRequest } from "./request";

/** マスターの全体の大きさとピークを、ここから測り直す。CLI の `aoto --live meter-reset`。 */
export const METER_RESET: OutsideRequest = { op: "meter_reset" };

/** 画面に出る文字。 */
export interface LoudnessShown {
  /** 直近 3 秒の大きさ、全体の大きさ (LUFS)、ピーク (dBTP)。測れなければ `—`。 */
  shortTerm: string;
  integrated: string;
  truePeak: string;
  /** ピークが 0 dB を超えた。 */
  over: boolean;
  /** 測れなかったところがある: 全体の大きさとピークは、鳴った音の一部からのもの。 */
  partial: boolean;
  /** 直近 0.4 秒の大きさまで入れた、読む文。 */
  told: string;
}

const short = (value: number | null): string => (value === null ? "—" : value.toFixed(1));
const said = (value: number | null, unit: string): string =>
  value === null ? "まだない" : `${value.toFixed(1)} ${unit}`;

const shownOf = (own: LiveLoudness): LoudnessShown => ({
  shortTerm: short(own.short_term_lufs),
  integrated: short(own.integrated_lufs),
  truePeak: short(own.true_peak_db),
  over: (own.true_peak_db ?? 0) > 0,
  partial: own.missing_ms > 0,
  told: [
    `直近 0.4 秒 ${said(own.momentary_lufs, "LUFS")}`,
    `直近 3 秒 (S) ${said(own.short_term_lufs, "LUFS")}`,
    `再生を始めてから (I) ${said(own.integrated_lufs, "LUFS")}`,
    `ピーク (TP) ${said(own.true_peak_db, "dBTP")}`,
    ...(own.missing_ms > 0
      ? [`* ${(own.missing_ms / 1000).toFixed(1)} 秒ぶんを測れなかったので、I と TP は、鳴った音の一部からのもの`]
      : []),
  ].join("、"),
});

/** 新しい値の文字。見た目も読む文も変わらなければ、前と同じ値 (同じオブジェクト): 描き直されない。測っていなければ null。 */
export function showLoudness(before: LoudnessShown | null, own: LiveLoudness | null): LoudnessShown | null {
  if (own === null) return null;
  const next = shownOf(own);
  return before?.told === next.told ? before : next;
}
