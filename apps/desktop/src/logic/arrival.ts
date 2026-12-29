// アプリから届いた表示の通り道。画面が描く表示にするのは、ここだけ: まず曲の並び (src/logic/heldSongs.ts)、次に、開いているクリップの
// 中身 (src/logic/openClip.ts) と、開いている曲の時間の線の点 (src/logic/openLine.ts) を入れる。React にも Tauri にも時計にも依存しない。
import type { Request, SentView, View } from "../types";
import type { Courier } from "./courier";
import { createHeldSongs } from "./heldSongs";
import { createOpenClip, type OpenClip } from "./openClip";
import { createOpenLine, type OpenLine } from "./openLine";
import type { Outcome, SentOutcome } from "./refusal";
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
  openClip: OpenClip;
  openLine: OpenLine;
}

const through = (outcome: SentOutcome, into: (sent: SentView) => View): Outcome =>
  outcome.ok ? { ok: true, view: into(outcome.view) } : outcome;

export function createArrival({ execute, readClip, readLine, after, opened, unread, unreadLine }: Wiring): Arrival {
  const songs = createHeldSongs({
    read: () => execute(SHOW),
    after,
    filled: (view) => {
      opened(openLine.seen(openClip.seen(view)));
    },
  });
  const openClip = createOpenClip({
    read: async (request) => through(await readClip(request), (sent) => openLine.seen(songs.seen(sent))),
    after,
    opened,
    unread,
  });
  const openLine = createOpenLine({
    read: async (request) => through(await readLine(request), (sent) => openClip.seen(songs.seen(sent))),
    after,
    opened,
    unread: unreadLine,
  });
  const seen = (sent: SentView) => openLine.seen(openClip.seen(songs.seen(sent)));
  return { execute: async (request) => through(await execute(request), seen), seen, openClip, openLine };
}
