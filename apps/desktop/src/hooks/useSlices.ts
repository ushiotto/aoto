import { useRef, useState } from "react";
import type { DocumentSession } from "./useDocumentSession";
import { whyNot } from "../logic/refusal";
import type { SessionState } from "../logic/session";
import { linesOf, liveLines, NO_LINES, type HeldLines, type SliceLines } from "../logic/sliceLines";
import { askSlices, cutSlices } from "../logic/sliceRequests";
import { slicedIn, slotMade, type Sliced } from "../logic/sliceWords";
import type { ClipId, SliceBy, Track, View } from "../types";
import { useBound } from "./useBound";
import { useShown } from "./useShown";

/** クリップを切り分ける操作と、まだ切っていない線。 */
export interface SliceActions {
  /** クリップごとの線。クリップが変わらないあいだは、欄を閉じても、ほかのクリップを開いても、なくさない。 */
  held: HeldLines;
  /** 線を、手で触ったものに替える。アプリには何も送らない。 */
  keep: (lines: SliceLines) => void;
  /** 切れ目を尋ねて、線を引く。返すのは、引けなかったわけ。あとの頼みか、手で触ったことに追い越されたら、何もせず null。 */
  ask: (seen: View, clip: ClipId, by: SliceBy) => Promise<string | null>;
  /** 線のとおりに切り、できたトラックを選ぶ。返すのは、切れなかったわけ。 */
  cut: (lines: SliceLines, seen: View, from: Track) => Promise<string | null>;
  /** 一部を聞く依頼を送るところと、音声の状態。 */
  sound: Pick<DocumentSession, "send"> & Pick<SessionState, "audio">;
  /** 切り分けたあとの知らせ。片づけたら null。 */
  end: Sliced | null;
  putAway: () => void;
}

interface Wiring extends Pick<DocumentSession, "read" | "sendFile" | "send"> {
  session: Pick<DocumentSession, "select" | "showSong"> & Pick<SessionState, "view" | "audio">;
}

/** 線を引いたあとか、尋ねているあいだに、クリップが変わった。 */
export const CHANGED = "クリップが変わったので、切れ目を外しました。もう 1 度、引いてください";

/** クリップの切り分け。線は画面だけのもので、切るまで、プロジェクトは変わらない。 */
export function useSlices({ read, sendFile, send, session }: Wiring): SliceActions {
  const { view, audio } = session;
  const [held, setHeld] = useBound<HeldLines>((own) => liveLines(own, view));
  const [end, setEnd] = useState<Sliced | null>(null);
  const reveal = useShown(session);
  /** 線を最後に替えたのが、何度めか。それより前に尋ねた答えは、使わない。 */
  const turn = useRef(0);

  const put = (lines: SliceLines) => {
    turn.current += 1;
    setHeld((now) => new Map(now ?? NO_LINES).set(lines.clip, lines));
  };
  const ask = async (seen: View, clip: ClipId, by: SliceBy): Promise<string | null> => {
    turn.current += 1;
    const own = turn.current;
    const delivery = await send(() => askSlices(seen, clip, by));
    if (turn.current !== own) return null;
    if (!delivery.sent || !delivery.outcome.ok) return whyNot(delivery);
    const { view: answered } = delivery.outcome;
    const lines = answered.sliced === undefined ? null : linesOf(answered.sliced, answered, clip, by);
    if (lines === null) return CHANGED;
    put(lines);
    return null;
  };
  const cut = async (lines: SliceLines, seen: View, from: Track): Promise<string | null> => {
    const now = await read();
    if (now === null) return "アプリの状態を読めませんでした。もう 1 度実行してください";
    const request = cutSlices(lines, seen, now);
    if (request === null) return CHANGED;
    const delivery = await sendFile(now, request);
    if (!delivery.sent || !delivery.outcome.ok) return whyNot(delivery);
    const made = slicedIn(delivery.outcome.view, from);
    setEnd(made);
    if (made !== null) reveal(slotMade(made));
    return null;
  };
  return {
    held: held ?? NO_LINES,
    keep: put,
    ask,
    cut,
    sound: { send, audio },
    end,
    putAway: () => {
      setEnd(null);
    },
  };
}
