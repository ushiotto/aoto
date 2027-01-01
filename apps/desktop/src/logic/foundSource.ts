// 見つけた音の行き先のうち、デバイスの欄に開いている音源の中身 (サンプラーかウェーブテーブル)。入れられるかは `sourceTarget`
// (src/logic/foundImport.ts)。DOM に依存しない。
import type { TrackId } from "../types";

export const SOURCE_ATTRIBUTE = "data-source";
export const sourceAttribute = (track: TrackId): { [SOURCE_ATTRIBUTE]: string } => ({
  [SOURCE_ATTRIBUTE]: String(track),
});
/** 属性に書いたトラックを読む。音源の中身の名前でなければ null。 */
export const parseSource = (name: string | null | undefined): TrackId | null =>
  /^\d+$/u.test(name ?? "") ? Number(name) : null;

/** 音源の中身に重ねて見せること: 運んでいる音が、どのトラックの音源の上にいて、離すと何が起きるか。 */
export interface SourceLanding {
  track: TrackId;
  label: string;
  isRefused: boolean;
}
