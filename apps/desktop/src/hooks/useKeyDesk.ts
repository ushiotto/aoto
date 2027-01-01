import { useRef, useState } from "react";
import {
  clearRequest,
  pressRequest,
  refusalOf,
  resetRequest,
  typedKey,
  type Editing,
  type KeyRefusal,
  type KeyRequest,
} from "../logic/keyChange";
import type { Press } from "../logic/chord";
import type { KeyRow } from "../types";
import type { OwnKeys } from "./useKeys";
import { useLanding } from "./useLanding";

/** 一覧の行の、キーのボタンに付ける、操作の名前。 */
const ROW_ATTRIBUTE = "data-key-row";
export const keyRow = (operation: string) => ({ [ROW_ATTRIBUTE]: operation });

export interface KeyDesk {
  /** 一覧に付ける: 閉じたあと、フォーカスを、替えた行に戻す。 */
  root: ReturnType<typeof useLanding<HTMLElement, string>>["root"];
  editing: Editing | null;
  /** 替えている操作の、いまの行。 */
  row: KeyRow | null;
  refused: KeyRefusal | null;
  /** 操作のキーを替えはじめる。null なら、すべてを既定に戻すかを尋ねる。 */
  edit: (operation: string | null) => void;
  toggleAdds: () => void;
  close: () => void;
  /** キーが押された。引き受けたら true。 */
  typed: (press: Press) => boolean;
  clear: () => void;
  reset: () => void;
  ask: (request: KeyRequest) => void;
}

/** 一覧でキーを替える欄。頼んだものが通ったら閉じ、断られたら、理由と、次にできることを出す。 */
export function useKeyDesk({ report, change }: Pick<OwnKeys, "report" | "change">): KeyDesk {
  const [editing, setEditing] = useState<Editing | null>(null);
  const [refused, setRefused] = useState<KeyRefusal | null>(null);
  const { root, land } = useLanding<HTMLElement, string>((own, at) =>
    at === null ? own : (own.querySelector<HTMLElement>(`[${ROW_ATTRIBUTE}="${at}"]`) ?? own),
  );
  const row = report?.operations.find(({ operation }) => operation === editing?.operation) ?? null;
  // 答えを待つあいだに、別の行を開いたか閉じたなら、答えで、いまの欄を動かさない。
  const latest = useRef<Editing | null>(null);
  const show = (next: Editing | null) => {
    latest.current = next;
    setEditing(next);
    setRefused(null);
  };
  const close = () => {
    show(null);
    land(editing?.operation ?? null);
  };
  const ask = (request: KeyRequest) => {
    setRefused(null);
    const mine = latest.current;
    const perform = async () => {
      const delivery = await change(request);
      if (latest.current !== mine) return;
      if (delivery.sent && delivery.outcome.ok) close();
      else setRefused(refusalOf(request, delivery));
    };
    void perform();
  };
  return {
    root,
    editing,
    row,
    refused,
    edit: (operation) => {
      show({ operation, adds: false });
    },
    toggleAdds: () => {
      if (editing !== null) show({ ...editing, adds: !editing.adds });
    },
    close,
    typed: (press) => {
      const key = typedKey(press);
      if (key === null || row === null) return false;
      // 欄を開いたキーを押したままなら、選んだのではない。
      if (!press.repeat) ask(pressRequest(row, key, editing?.adds === true));
      return true;
    },
    clear: () => {
      if (row !== null) ask(clearRequest(row.operation));
    },
    reset: () => {
      ask(resetRequest(editing?.operation ?? null));
    },
    ask,
  };
}
