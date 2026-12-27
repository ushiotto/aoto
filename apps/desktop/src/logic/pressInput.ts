// 押したこと (指、マウス、キー) を、押し下げたときの持ち主 (src/logic/pressOwner.ts) に渡す。部品の名前 (`data-map`) を受け取り、部品に
// 届けてよいかを答える。DOM には依存しない。
import type { PartName, Picker, Press, PressOwner } from "./pressOwner";

/** キー 1 つのうち、使うもの。 */
export interface KeyDown {
  key: string;
  repeat: boolean;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
}
/**
 * キーをどうするか。`pass` はいつもどおり、`swallow` は誰にも届けない (選ぶなら、もう選んだ)。`guarded` は、フォーカスのある部品を変える
 * もの (矢印、Delete、書き換えを始める) を除いて、いつもどおり: 選ぶあいだも、マス目の上は動ける。
 */
export type Verdict = "pass" | "swallow" | "guarded";

/** 部品を動かさないキー。 */
const APART: ReadonlySet<string> = new Set(["Tab", "Escape", "Shift", "Alt", "Meta", "Control"]);

export interface PressInput {
  /** どれも、戻り値が true なら、部品に届けない。`pointed` は、指で押した `click` か (キーや読み上げの道具なら false)。 */
  pointerDown: (name: PartName) => boolean;
  mouseDown: (name: PartName) => boolean;
  click: (name: PartName, pointed: boolean) => boolean;
  doubleClick: (name: PartName) => boolean;
  keyDown: (key: KeyDown, name: PartName, on: "button" | "select" | null) => Verdict;
  keyUp: (key: string) => void;
  /** フォーカスを、消えた部品から隣へ継いだ: いま押したままのキーは、消えたものに向けて押したもの。放すまで、隣には効かせない。 */
  handedOn: () => void;
}

export function createPressInput(owner: PressOwner, choose: (by: Picker, name: string) => void): PressInput {
  /** いまの指の押し下げ。`click` を受け取ったら null。 */
  let pointer: Press | null = null;
  /** 最後の指の押し下げを、部品に届けなかったか (`dblclick` は、2 度めの `click` のあとに来る)。 */
  let swallowed = false;
  /** 押したままのキー。 */
  const held = new Map<string, Press>();
  const spent = new Set<string>();
  /** Space の `click` は、放したすぐあとに来る。`up` は、放したあとか (次の入力が来たら、もう来ない)。 */
  let space: { press: Press; up: boolean } | null = null;
  const forgetSpace = () => {
    if (space?.up === true) space = null;
  };

  const pick = (press: Press) => {
    const chosen = owner.choice(press);
    if (chosen !== null) choose(chosen.by, chosen.name);
  };
  const same = (press: Press | null, name: PartName) => (press?.name === name ? press : owner.press(name));
  return {
    pointerDown(name) {
      forgetSpace();
      pointer = owner.press(name);
      swallowed = pointer.taken;
      return pointer.taken;
    },
    mouseDown: (name) => same(pointer, name).taken,
    click(name, pointed) {
      const press = same(pointed ? pointer : (space?.press ?? null), name);
      if (pointed) pointer = null;
      else if (press === space?.press) space = null;
      if (press.taken) pick(press);
      return press.taken;
    },
    doubleClick: (name) => swallowed || owner.press(name).taken,
    keyDown({ key, repeat, metaKey, ctrlKey, altKey }, name, on) {
      if (!repeat) forgetSpace();
      const before = held.get(key);
      if (repeat) {
        if (spent.has(key) || (before !== undefined && !owner.holds(before, name))) return "swallow";
      } else {
        spent.delete(key);
        held.set(key, owner.press(name));
      }
      const press = held.get(key) ?? owner.press(name);
      if (key === " ") {
        if (!repeat) space = { press, up: false };
        return press.taken && on === "select" ? "swallow" : "pass";
      }
      if (!press.taken || metaKey || APART.has(key)) return "pass";
      if (key !== "Enter" || ctrlKey || altKey) return "guarded";
      if (!repeat) pick(press);
      return "swallow";
    },
    keyUp(key) {
      if (key === " " && space !== null) space = { ...space, up: true };
      held.delete(key);
      spent.delete(key);
    },
    handedOn() {
      for (const key of held.keys()) spent.add(key);
    },
  };
}
