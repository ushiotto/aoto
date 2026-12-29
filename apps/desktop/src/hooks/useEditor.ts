import { useLayoutEffect, useState } from "react";
import { execute, readClip, readLine } from "../api";
import { createArrival, type Arrival } from "../logic/arrival";
import type { Courier } from "../logic/courier";
import { createEditor, type Editor } from "../logic/editor";
import { EMPTY_HAND, type Hand } from "../logic/hand";
import { createOutbox, type Outbox } from "../logic/outbox";
import type { Chosen, SessionEvent } from "../logic/session";
import type { Request, View } from "../types";
import { useAfter } from "./useAfter";

interface Desk {
  /** 画面が消えたら、待っているものをすべてやめる時計。 */
  after: Courier["after"];
  /** アプリに依頼する。答えには、開いているクリップの中身が、手元にあれば付いている。 */
  execute: Courier["execute"];
  openClip: Arrival["openClip"];
  /** アプリから届いた表示に、曲の並びと、開いているクリップの中身を入れる。届いたものは、どれもここを通る。 */
  arrived: Arrival["seen"];
  outbox: Outbox;
  editor: Editor;
  hand: Hand;
}

/**
 * 依頼の列と、操作の入口と、開いているクリップの持ち主を 1 つずつ作り、つまみの値の状態を、画面に出すために写しておく。`emit` は、答えを
 * 待っている依頼と、届いたクリップの中身を、画面の状態に伝える口。
 */
export function useEditor(emit: (event: SessionEvent) => void): Desk {
  const after = useAfter();
  const [hand, setHand] = useState(EMPTY_HAND);
  const [desk] = useState(() => {
    const arrival = createArrival({
      execute,
      readClip,
      readLine,
      after,
      opened: (view) => {
        editor.opened(view);
        emit({ kind: "opened", view });
      },
      unread: (why) => {
        emit({ kind: "unopened", why });
      },
      // 線を開く欄は、まだない (#50)。
      unreadLine: () => {},
    });
    const { execute: ask, seen: arrived, openClip, openLine } = arrival;
    const waiting = (request: Request) => {
      emit({ kind: "waiting", request });
    };
    const outbox = createOutbox({
      execute: ask,
      withClip: openClip.forSending,
      withLine: openLine.forSending,
      after,
      waiting,
    });
    const editor = createEditor({ outbox, after, now: Date.now, changed: setHand });
    return { execute: ask, openClip, arrived, outbox, editor };
  });
  return { ...desk, after, hand };
}

/** 選んでいるスロットか配置のクリップを、`owner` に開かせる。手元に中身があれば、描く前に入る (欄が空になる瞬間を見せない)。 */
export function useOpenClip(owner: Arrival["openClip"], view: View | null, selected: Chosen | null): void {
  useLayoutEffect(() => {
    owner.want(view, selected);
  }, [owner, view, selected]);
}
