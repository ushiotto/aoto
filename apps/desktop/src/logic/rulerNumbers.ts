// 曲の目盛りの小節の番号のうち、拍子の旗が重なって読めないもの。DOM に依存しない。

import type { Flag } from "./songSignature";
import { formatSignature } from "./transport";

/** 目盛りの字 1 つの幅 (px)。等幅で、少し広めに見る。 */
const FIGURE = 7.3;
/** 線から番号まで (px)。`.song-bar` の text-indent と線。 */
const INDENT = 5;
/** 旗の、字のほかの幅 (px)。`.song-flag` の padding と枠。 */
const FRAME = 12;

/** 旗に書く、小節の番号と拍子。 */
export const flagText = ({ bar, signature }: Pick<Flag, "bar" | "signature">): string =>
  `${bar} ${formatSignature(signature)}`;

/** `left` の線の番号に、旗が重なるか。一部でも隠れると、321 が 32 に見えるので、番号ごと書かない。 */
export function isCovered(left: number, bar: number, flags: readonly Flag[]): boolean {
  const start = left + INDENT;
  const end = start + `${bar}`.length * FIGURE;
  return flags.some((flag) => {
    const width = flag.thin ?? flagText(flag).length * FIGURE + FRAME;
    return flag.left < end && flag.left + width > start;
  });
}
