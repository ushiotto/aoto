// スクロールする一覧の、見えている範囲の外に続きがあるか。DOM に依存しない。

/** 続きがある側。 */
export type More = "none" | "above" | "below" | "both";

/** 端の、続きとはみなさない差 (px)。スクロールの位置は端数を持ち、高さは丸められている。 */
const SLACK = 1;

export function moreOf(box: { scrollTop: number; clientHeight: number; scrollHeight: number }): More {
  const above = box.scrollTop > SLACK;
  const below = box.scrollHeight - box.clientHeight - box.scrollTop > SLACK;
  if (above && below) return "both";
  if (above) return "above";
  return below ? "below" : "none";
}
