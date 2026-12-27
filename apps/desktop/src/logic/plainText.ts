// ファイルの名前にある、見えないまま表示を変える字: 改行などの制御文字と、字の並ぶ向きを変えるもの (U+202E など)。
//
// 画面では、しるしに替える。そのままでは、行が割れたり、`gnp.wav` が `vaw.png` に見えたりして、違うファイルに見える。

const HIDDEN = /[\p{Cc}\p{Zl}\p{Zp}\p{Bidi_Control}]/gu;

/** `text` の、見えない字 1 つずつを `mark` に替える。 */
export const markHidden = (text: string, mark: (letter: string) => string): string => text.replaceAll(HIDDEN, mark);

/** 画面に出す形 (`a⟨U+202E⟩b`)。依頼には使わない。 */
export const plain = (text: string): string =>
  markHidden(text, (letter) => `⟨U+${(letter.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}⟩`);
