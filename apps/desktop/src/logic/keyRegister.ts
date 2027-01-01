// キーの登録簿 (src/logic/keymap.ts) のうち、アプリと CLI が要るもの: キーのある操作の名前・呼び名・既定のキー・効く場所・替えられない理由。
// crates/aoto-file/src/keys/register.json は、ここから作る (src/logic/keyRegister.test.ts)。
import type { Operation } from "./keyPress";
import { keyText } from "./keyText";

/** 人がキーを替えられない理由。矢印がいくつも付いた行は、押した矢印の向きで、することが変わる。 */
export function fixedBy({
  chords,
  fixed,
}: Pick<Operation, "chords" | "fixed">): "menu" | "dialog" | "direction" | null {
  const arrows = new Set(chords.map(({ key }) => key).filter((key) => key.startsWith("Arrow")));
  return fixed ?? (arrows.size > 1 ? "direction" : null);
}

export const keyRegister = (operations: readonly Operation[]) =>
  operations
    .filter(({ chords }) => chords.length > 0)
    .map((operation) => {
      const fixed = fixedBy(operation) ?? undefined;
      return {
        id: operation.id,
        label: operation.label,
        keys: Array.from(new Set(operation.chords.map((chord) => keyText(chord)))),
        areas: operation.areas,
        // 替えられるなら undefined: JSON には、項目ごと出ない。
        fixed,
      };
    });
