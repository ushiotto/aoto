// どのキーが、どこで、何をするか。押せるものをすべて押して、文字の表にする (src/test/keyTable.test.ts が、置いてある表と比べる)。
import { LOCAL_OPS, type Area, type LocalOp } from "../logic/localOp";
import { resolve } from "../logic/keymap";
import type { Field, Press } from "../logic/keyPress";
import { view } from "./fixtures";

const LETTERS = Array.from("abcdefghijklmnopqrstuvwxyz0123456789 ,./-=+;:'\"[]{}\\|`~!@#$%^&*()_?<>す");
const NAMED = [
  ...["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Enter", "Escape", "Tab", "Backspace", "Delete"],
  ...["PageUp", "PageDown", "Home", "End", "Insert", "Dead", "Process"],
  ...Array.from({ length: 12 }, (_, at) => `F${at + 1}`),
];
const AREAS: readonly Area[] = [
  ...(["global", "grid", "track", "scene", "song", "roll", "velocity", "clip", "lane", "line"] as const),
  ...(["warp", "slice", "table", "lfo", "browser", "pads", "chain", "dialog"] as const),
];
const FIELDS: readonly Field[] = [null, "text", "select", "button"];
/** 部品が、何も引き受けないときと、すべてを引き受けるとき。 */
const OFFERS: readonly (readonly [name: string, local: readonly LocalOp[]])[] = [
  ["", []],
  [" (all offered)", LOCAL_OPS],
];
const STATE = { view: view(), selected: { track: 10, scene: 1 }, lifted: null };
const HELD = [1, 2, 4, 8] as const;

/** 修飾キーの組 (`bits` の 16 通り) と、キー 1 つ。文字は、⇧ があれば大文字で届く。 */
function pressOf(name: string, bits: number): Press {
  const [metaKey, shiftKey, altKey, ctrlKey] = HELD.map((bit) => (bits & bit) !== 0);
  return {
    key: shiftKey === true && name.length === 1 ? name.toUpperCase() : name,
    metaKey: metaKey === true,
    shiftKey: shiftKey === true,
    altKey: altKey === true,
    ctrlKey: ctrlKey === true,
    isComposing: false,
    repeat: false,
  };
}

const named = (name: string, bits: number): string =>
  [
    ...["cmd", "shift", "alt", "ctrl"].filter((_, at) => (bits & (HELD[at] ?? 0)) !== 0),
    name === " " ? "Space" : name,
  ].join("+");

/** 当たった操作と、画面だけの操作なら、その中身。 */
function outcome(press: Press, area: Area, field: Field, local: readonly LocalOp[]): string | null {
  const found = resolve(press, { area, field, note: null, local }, STATE);
  if (found === null) return null;
  const { id, effect } = found;
  if (effect?.kind === "file") return `${id} = ${effect.action}`;
  return effect?.kind === "ui" ? `${id} = ${JSON.stringify(effect.op)}` : id;
}

/** 表の行: `キー | 欄 | 場所 | 操作`。載っていない組は、何もしない。 */
export function keyTable(): string[] {
  const rows: string[] = [];
  for (const name of [...LETTERS, ...NAMED]) {
    for (let bits = 0; bits < 16; bits += 1) {
      const press = pressOf(name, bits);
      for (const field of FIELDS) {
        for (const [offer, local] of OFFERS) {
          const places = new Map<string, Area[]>();
          for (const area of AREAS) {
            const what = outcome(press, area, field, local);
            if (what !== null) places.set(what, [...(places.get(what) ?? []), area]);
          }
          for (const [what, areas] of places)
            rows.push(`${named(name, bits)} | ${field ?? "-"}${offer} | ${areas.join(" ")} | ${what}`);
        }
      }
    }
  }
  return rows;
}
