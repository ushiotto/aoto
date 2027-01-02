// ショートカットの一覧から行を探す: 打った言葉と、キーの付き方で絞る。
import { isChanged } from "./keyChange";
import { shortcutRows, type ShortcutRow } from "./keyHelp";
import type { Operation } from "./keyPress";
import type { KeyReport } from "../types";

/** キーの付き方での絞り方と、その見せ方。 */
export const KEY_KINDS = {
  all: "すべての操作",
  keyed: "キーのある操作",
  free: "キーは無いが、付けられる操作",
  changed: "既定から替えた操作",
} as const;
export type KeyKind = keyof typeof KEY_KINDS;
export const isKeyKind = (name: string): name is KeyKind => Object.hasOwn(KEY_KINDS, name);

export interface KeyFind {
  words: string;
  kind: KeyKind;
}
export const EVERY_KEY: KeyFind = { words: "", kind: "all" };

const plain = (text: string) => text.normalize("NFKC").toLowerCase();

/** 絞った行。言葉は、名前・キー (`⌘S`)・効く場所・CLI の行のどこかに、すべて入っているものに当たる。並びは変えない。 */
export function foundRows(operations: readonly Operation[], report: KeyReport | null, find: KeyFind): ShortcutRow[] {
  const own = new Map((report?.operations ?? []).map((row) => [row.operation, row]));
  const words = plain(find.words)
    .split(/\s+/u)
    .filter((word) => word !== "");
  const isKind = ({ id, keys }: ShortcutRow): boolean => {
    const row = own.get(id);
    switch (find.kind) {
      case "all":
        return true;
      case "keyed":
        return keys !== "";
      case "free":
        return keys === "" && row !== undefined && row.fixed === undefined;
      case "changed":
        return row !== undefined && isChanged(row);
      default:
        return find.kind satisfies never;
    }
  };
  return shortcutRows(operations).filter((row) => {
    const text = plain([row.label, row.keys, row.where, row.cli].join(" "));
    return isKind(row) && words.every((word) => text.includes(word));
  });
}
