// 文書を離れる前に、録っているものを文書に入れる。React にも Tauri にも依存しない。
import type { NoteRecording, View } from "../types";
import { unplacedText } from "./noting";
import type { Delivery } from "./outbox";
import { layRequest } from "./performing";
import { stopRequest } from "./recording";
import { whyNot } from "./refusal";
import type { PerformRequest, StopRequest } from "./request";

/** 録っていたものを終えたあとの表示。`problem` は、置けなかった・終えられなかった理由。 */
export interface Laid {
  view: View;
  problem: string | null;
}

/** 演奏 `turn` を、曲に並べられなかった理由。 */
function problemOf(view: View, turn: number): string | null {
  const { song_recorded: result } = view;
  const why = result?.turn === turn ? unplacedText(result, view) : null;
  return why === null ? null : `演奏を曲に並べられませんでした: ${why}`;
}

type Send = (request: PerformRequest | StopRequest) => Promise<Delivery>;
type Read = () => Promise<View | null>;

/** 弾いた音 `take` を、クリップに置けなかった理由。 */
function unplaced(view: View, take: string): string | null {
  const { note_recorded: result } = view;
  const why = result?.take === take ? unplacedText(result, view) : null;
  return why === null ? null : `弾いた音を、クリップに置けませんでした: ${why}`;
}

/**
 * 録っているノートを、クリップに置く。1 度めで終わるのは次の境界なので、まだ録っていれば、もう 1 度頼む: アプリは、その場で置く。
 * 2 度めが断られるのは、そのあいだに境界が来て、もう置いたとき。
 */
async function placeNotes(view: View, live: NoteRecording, send: Send, read: Read): Promise<Laid> {
  let delivery = await send(stopRequest(live));
  if (delivery.sent && delivery.outcome.ok && delivery.outcome.view.note_recording?.take === live.take)
    delivery = await send(stopRequest(live));
  const now = delivery.sent && delivery.outcome.ok ? delivery.outcome.view : ((await read()) ?? view);
  const goesOn = now.note_recording?.take === live.take;
  return {
    view: now,
    problem: goesOn ? `ノートの録音を終えられませんでした: ${whyNot(delivery)}` : unplaced(now, live.take),
  };
}

/**
 * 文書を離れる (新規・開く・閉じる) 前に、録っている演奏を終えて曲に並べるか、録っているノートをクリップに置く (両方は、録れない):
 * 演奏したものは、押し間違いでは消えず、そのあとの保存に入る。まだ録り始まっていないか、何も弾いていなければ、何も送らない。
 */
export async function layFirst(view: View, send: Send, read: Read): Promise<Laid> {
  const { song_recording: live, note_recording: noting } = view;
  if (noting !== undefined && noting.notes > 0) return placeNotes(view, noting, send, read);
  if (live?.began === undefined) return { view, problem: null };
  const delivery = await send(layRequest(view, live));
  if (delivery.sent && delivery.outcome.ok) {
    const { view: laid } = delivery.outcome;
    return { view: laid, problem: problemOf(laid, live.turn) };
  }
  // 頼むより先に、ひとりでに終わっていたかもしれない (曲が止まった、など)。
  const now = (await read()) ?? view;
  const goesOn = now.song_recording?.turn === live.turn;
  return { view: now, problem: goesOn ? `演奏を終えられませんでした: ${whyNot(delivery)}` : problemOf(now, live.turn) };
}
