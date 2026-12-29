// キーの書き方: 押したキーと、表 (src/logic/keymap.ts) のキーを、同じ形にして比べる。React にも DOM にも依存しない。

/** キーを 1 つ押したこと (`KeyboardEvent` のうち、使うものだけ)。 */
export interface Press {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  /** 日本語入力などの変換中。 */
  isComposing: boolean;
  /** 変換を確定するキーは、ブラウザによっては `isComposing` が false で、`keyCode` が 229。 */
  keyCode?: number;
  /** 押しっぱなしで繰り返されたもの。 */
  repeat: boolean;
}

/** 既定のキー。`key` は、小文字の 1 文字か、キーの名前 (`Escape`、`ArrowLeft`、` ` = Space)。 */
export interface Chord {
  key: string;
  meta?: true;
  shift?: true;
  /** Option。矢印と Enter とだけ使う: 文字のキーは、Option で別の文字になる。 */
  alt?: true;
}

/** 変換中 (日本語入力) のキーか。変換中のキーは、どの操作にも当てない。 */
export const isComposing = (press: Press): boolean => press.isComposing || press.keyCode === 229;

/** 押したキーを、表のキーの書き方にする。Ctrl と、矢印と Enter のほかの Option を使う操作は無いので、押されていれば null。 */
export function chordOf(press: Press): Chord | null {
  if (press.ctrlKey || (press.altKey && press.key !== "Enter" && !press.key.startsWith("Arrow"))) return null;
  const name = press.key.length === 1 ? press.key.toLowerCase() : press.key;
  return {
    key: name,
    ...(press.metaKey ? { meta: true } : {}),
    ...(press.shiftKey ? { shift: true } : {}),
    ...(press.altKey ? { alt: true } : {}),
  };
}

export const sameChord = (a: Chord, b: Chord): boolean =>
  a.key === b.key &&
  (a.meta === true) === (b.meta === true) &&
  (a.shift === true) === (b.shift === true) &&
  (a.alt === true) === (b.alt === true);
