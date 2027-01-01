// キーの、文字での書き方 (`cmd+shift+s`)。設定ファイル・CLI・アプリが使う形で、読み方の決まりは Rust にある
// (crates/aoto-file/src/keys/key.rs。答え合わせ: 一覧のキーがどれも、Rust が書く形のままかを、register.rs のテストが見る)。
import type { Chord } from "./chord";

const NAMES: Readonly<Record<string, string>> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  PageUp: "pageup",
  PageDown: "pagedown",
  Home: "home",
  End: "end",
  Backspace: "backspace",
  Delete: "delete",
  " ": "space",
  Enter: "enter",
  Escape: "escape",
  Tab: "tab",
};

export const isSign = (key: string): boolean => key.length === 1 && key !== " " && !/^[a-z]$/u.test(key);

const KEYS = new Map(Object.entries(NAMES).map(([key, name]) => [name, key]));

/**
 * 文字で書いたキーに当たる押し方。記号と数字は、⇧ があってもなくても当たる: どの記号に ⇧ が要るかは、キーボードで違う。
 * 読むのは、アプリが {@link keyText} と同じ形で答えたものだけ。
 */
export function chordsOf(text: string): Chord[] {
  // いちばん後ろの「+」は、キーそのもの。
  const at = text.slice(0, -1).lastIndexOf("+");
  const held = at === -1 ? [] : text.slice(0, at).split("+");
  const name = text.slice(at + 1);
  const key = KEYS.get(name) ?? (/^f\d+$/u.test(name) ? name.toUpperCase() : name);
  const chord: Chord = {
    key,
    ...(held.includes("cmd") ? { meta: true } : {}),
    ...(held.includes("shift") ? { shift: true } : {}),
    ...(held.includes("alt") ? { alt: true } : {}),
  };
  return isSign(key) ? [chord, { ...chord, shift: true }] : [chord];
}

/** キーを、文字で書く。記号と数字には `shift` を書かない: 文字がもう決まっている。 */
export function keyText({ key, meta, alt, shift }: Chord): string {
  const held = [
    meta === true ? "cmd+" : "",
    alt === true ? "alt+" : "",
    shift === true && !isSign(key) ? "shift+" : "",
  ];
  return `${held.join("")}${NAMES[key] ?? key.toLowerCase()}`;
}
