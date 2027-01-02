import { useState } from "react";
import { execute, readClip, readLine } from "../api";
import { createArrival, type Arrival } from "../logic/arrival";
import { createEditor, type Editor } from "../logic/editor";
import { EMPTY_HAND, type Hand } from "../logic/hand";
import { createOutbox, type Outbox } from "../logic/outbox";
import type { SessionEvent } from "../logic/session";
import type { Request } from "../types";
import { useAfter } from "./useAfter";
import { useMovingFeed } from "./useMoving";

interface Desk {
  /** 画面が消えたら、待っているものをすべてやめる時計。 */
  after: ReturnType<typeof useAfter>;
  /** アプリに依頼する。答えには、開いているクリップの中身が、手元にあれば付いている。 */
  execute: Arrival["execute"];
  openClip: Arrival["openClip"];
  openLine: Arrival["openLine"];
  /** アプリから届いた表示に、曲の並びと、開いているクリップの中身を入れる。届いたものは、どれもここを通る。 */
  arrived: Arrival["seen"];
  endOf: Arrival["ended"];
  outbox: Outbox;
  editor: Editor;
  /** 線が動かしている値。 */
  moving: ReturnType<typeof useMovingFeed>;
  hand: Hand;
}

/**
 * 依頼の列と、操作の入口と、開いているクリップの持ち主を 1 つずつ作り、つまみの値の状態を、画面に出すために写しておく。`emit` は、答えを
 * 待っている依頼と、届いたクリップの中身を、画面の状態に伝える口。
 */
export function useEditor(emit: (event: SessionEvent) => void): Desk {
  const after = useAfter();
  const [hand, setHand] = useState(EMPTY_HAND);
  const moving = useMovingFeed();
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
      unreadLine: (why) => {
        emit({ kind: "unread", why });
      },
    });
    const { execute: ask, seen: arrived, ended: endOf, lists, openClip, openLine } = arrival;
    const waiting = (request: Request) => {
      emit({ kind: "waiting", request });
    };
    const outbox = createOutbox({
      execute: ask,
      withClip: openClip.forSending,
      withLine: openLine.forSending,
      withLists: lists.forSending,
      after,
      waiting,
    });
    const editor = createEditor({
      outbox,
      after,
      now: Date.now,
      changed: setHand,
      heard: moving,
    });
    return { execute: ask, openClip, openLine, arrived, endOf, outbox, editor };
  });
  return { ...desk, after, hand, moving };
}
