// 長い名前を、真ん中で切る: 同じ書き出しの名前は、うしろで見分ける。頭 (足りなければ縮む) と、いつも見せるうしろに分ける。

const segmenter = new Intl.Segmenter();

/** `[頭, うしろ]`。つなげると、もとの文字列。見た目の 1 文字の途中では分けない。短ければ、うしろは空。 */
export function cutMiddle(text: string, tail: number): [string, string] {
  const letters = Array.from(segmenter.segment(text), ({ segment }) => segment);
  if (letters.length <= tail) return [text, ""];
  return [letters.slice(0, -tail).join(""), letters.slice(-tail).join("")];
}
