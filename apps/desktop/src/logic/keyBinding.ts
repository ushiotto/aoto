// 人が選んだキーを、登録簿 (src/logic/keymap.ts) に重ねる。替えるのはキーだけで、することも、効く場所も、表のまま。
import type { KeyReport } from "../types";
import type { Operation } from "./keyPress";
import { chordsOf } from "./keyText";

const isSame = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((key, at) => key === b[at]);

/**
 * いまのキーの付いた表。既定のままの行は、表の行そのもの: 割り当てを替えていなければ、どのキーも前と 1 つも違わない
 * (src/test/keyTable.test.ts)。まだ読めていなければ (null)、既定のまま。
 */
export function bound<O extends Operation>(operations: readonly O[], report: KeyReport | null): readonly O[] {
  const changed = new Map(
    (report?.operations ?? []).filter((row) => !isSame(row.keys, row.default)).map((row) => [row.operation, row.keys]),
  );
  if (changed.size === 0) return operations;
  return operations.map((operation) => {
    const keys = changed.get(operation.id);
    return keys === undefined ? operation : { ...operation, chords: keys.flatMap((key) => chordsOf(key)) };
  });
}
