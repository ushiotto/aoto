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

const isSign = (key: string): boolean => key.length === 1 && key !== " " && !/^[a-z]$/u.test(key);

/** キーを、文字で書く。記号と数字には `shift` を書かない: 文字がもう決まっている。 */
export function keyText({ key, meta, alt, shift }: Chord): string {
  const held = [
    meta === true ? "cmd+" : "",
    alt === true ? "alt+" : "",
    shift === true && !isSign(key) ? "shift+" : "",
  ];
  return `${held.join("")}${NAMES[key] ?? key.toLowerCase()}`;
}
