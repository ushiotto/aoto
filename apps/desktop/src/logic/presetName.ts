// プリセットの名前を、画面に出す・読み上げる形にする。
//
// 名前には、続いた空白や、見た目が空白と同じ文字も入れられる。画面はそれをつぶすので、そのままでは、違う名前が同じに見え、同じに聞こえる。
// 名前に使えない `:` ではさんだしるしに替える: しるしの形の名前は作れないので、違う名前は、いつも違って見える。

/** aoto に入っているプリセットの名前の頭。 */
const FACTORY = "factory:";
export const isFactory = (name: string): boolean => name.startsWith(FACTORY);

/** 名前だけ (aoto に入っているものの印を除く)。探すときに見るもの。 */
export const labelOf = (name: string): string => (isFactory(name) ? name.slice(FACTORY.length) : name);

/** 空白と、見えない文字の続き。 */
const UNSEEN = /[\p{C}\p{Z}]+/gu;

/** 同じ文字の続き 1 つのしるし。 */
function markOf(run: string): string {
  const count = Array.from(run).length;
  const code = (run.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0");
  if (run.startsWith(" ")) return `空白×${count}`;
  return count === 1 ? `U+${code}` : `U+${code}×${count}`;
}

/** 画面に出す・読み上げる名前。字のあいだの、ふつうの空白 1 つは、そのまま。 */
export function shownName(name: string): string {
  const label = labelOf(name);
  return label.replaceAll(UNSEEN, (run, at: number) => {
    const inside = at > 0 && at + run.length < label.length;
    return run === " " && inside ? run : `:${(run.match(/(.)\1*/gsu) ?? []).map((same) => markOf(same)).join("+")}:`;
  });
}
