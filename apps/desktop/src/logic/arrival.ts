// アプリから届いた表示の通り道。画面が描く表示にするのは、ここだけ: まずトラックの並び (src/logic/heldLists.ts)、次に、開いているクリップの
// 中身 (src/logic/openClip.ts) と、開いている曲の時間の線の点 (src/logic/openLine.ts) を入れる。React にも Tauri にも時計にも依存しない。
import { isNewer } from "./viewOrder";
import type { JobEnd, Refusal, Request, SentView, View } from "../types";
import type { Courier } from "./courier";
import { createHeldLists, type HeldLists } from "./heldLists";
import type { HeardEnd } from "./jobs";
import { createOpenClip, type OpenClip } from "./openClip";
import { createOpenLine, type OpenLine } from "./openLine";
import type { Outcome, SentOutcome } from "./refusal";
import { explained } from "./refusals/command";
import { SHOW, type ClipRequest, type LineRequest } from "./request";

interface Wiring {
  execute: (request: Request) => Promise<SentOutcome>;
  readClip: (request: ClipRequest) => Promise<SentOutcome>;
  readLine: (request: LineRequest) => Promise<SentOutcome>;
  after: Courier["after"];
  /** 足りないものを読んだ答えと、そろった表示。 */
  opened: (view: View) => void;
  /** 開いているクリップを読めない理由。 */
  unread: (why: string | null) => void;
  /** 開いている線を読めない理由。 */
  unreadLine: (why: string | null) => void;
}

export interface Arrival {
  /** アプリに依頼する。答えの表示は、{@link Arrival.seen} を通したもの。 */
  execute: Courier["execute"];
  /** 届いた表示を、画面が描く表示にする。待たない。 */
  seen: (sent: SentView) => View;
  /** 届いた仕事の終わりを、画面の形にする: 表示は {@link Arrival.seen} を通し、断りには画面の文を付ける。 */
  ended: (end: JobEnd) => HeardEnd;
  lists: HeldLists;
  openClip: OpenClip;
  openLine: OpenLine;
}

export function createArrival({ execute, readClip, readLine, after, opened, unread, unreadLine }: Wiring): Arrival {
  let newest: View | null = null;
  /** 断りに、画面の文を付ける。名前は、最後に届いた表示のもの。 */
  const told = (refusal: Refusal) => explained(refusal, newest?.project);
  const through = (outcome: SentOutcome, into: (sent: SentView) => View): Outcome =>
    outcome.ok ? { ok: true, view: into(outcome.view) } : { ok: false, refusal: told(outcome.refusal) };
  const lists = createHeldLists({
    read: () => execute(SHOW),
    after,
    filled: (view) => {
      opened(openLine.seen(openClip.seen(view)));
    },
  });
  const openClip = createOpenClip({
    read: async (request) => through(await readClip(request), (sent) => openLine.seen(lists.seen(sent))),
    after,
    opened,
    unread,
  });
  const openLine = createOpenLine({
    read: async (request) => through(await readLine(request), (sent) => openClip.seen(lists.seen(sent))),
    after,
    opened,
    unread: unreadLine,
  });
  const seen = (sent: SentView): View => {
    const view = openLine.seen(openClip.seen(lists.seen(sent)));
    if (isNewer(view, newest)) newest = view;
    return view;
  };
  const ended = ({ view, refusal, ...end }: JobEnd): HeardEnd => ({
    ...end,
    ...(view && { view: seen(view) }),
    ...(refusal && { refusal: told(refusal) }),
  });
  return { execute: async (request) => through(await execute(request), seen), seen, ended, lists, openClip, openLine };
}
