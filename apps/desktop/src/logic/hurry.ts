// 前の依頼の答えが返らないときに、音を止める依頼を、列 (src/logic/outbox.ts) を追い越して送ること。
import type { Request, View } from "../types";
import { attempt, type Courier } from "./courier";
import type { Delivery } from "./outbox";
import { STOP_SONG } from "./request";
import { startsOf, stopsOf, type Voice } from "./silencing";
import { isRequest, type Entry } from "./waiting";

/**
 * 止める依頼が、列で順番を待つ長さ (ミリ秒)。過ぎたら、追い越す。アプリがふつうに答えていれば、ここまで待たない: 順番は変わらず、
 * 止める直前に動かしたつまみの値も、止める前に届く。
 */
export const PATIENCE_MS = 100;

/**
 * 逆にするものを、押したときに鳴っていたかで、止めるか鳴らすかに決める。列に、まだ送っていない自分の起動・停止があれば、いちばんあとの
 * ものが通ったあとの向きで決める。送る依頼は変えない (ふつうは、アプリが決める)。決めたことは、追い越すときと、捨てるときに使う。
 */
export function meant(voice: Voice, queue: readonly Pick<Entry, "voice">[], playing: boolean): Voice {
  if (voice === null || !("turns" in voice)) return voice;
  const sound = voice.turns;
  const last = queue.findLast((own) => startsOf(own.voice()) === sound || stopsOf(own.voice()).includes(sound));
  const isGoing = last === undefined ? playing : startsOf(last.voice()) === sound;
  return isGoing ? { stops: [sound] } : { starts: sound };
}

/** 列のうち、追い越すのに要るもの。 */
interface Line {
  courier: Courier;
  queue: Entry[];
  /** 送らないことになった依頼を、列から除く。その数を返す。 */
  drop: (unwanted: readonly Entry[]) => number;
  finish: (entry: Entry, delivery: Delivery) => void;
  /** 文書の外の依頼の答え。 */
  remember: (view: View) => void;
}

export interface Rush {
  /** 追い越して送った停止と、その答えを受け取り終わるまで。 */
  rushing: Map<Entry, Promise<void>>;
  /** `entry` が、まだ列に残っていて、音を止めるものなら、前の答えを待たずに送る。 */
  rush: (entry: Entry) => void;
}

export function createRush({ courier, queue, drop, finish, remember }: Line): Rush {
  const rushing = new Map<Entry, Promise<void>>();
  const send = async (entry: Entry, request: Request, dropped: number) => {
    const outcome = await attempt(courier, request, entry.quiet);
    rushing.delete(entry);
    if (outcome.ok && entry.chain === null) remember(outcome.view);
    finish(entry, { sent: true, request, outcome, dropped, hurried: true });
  };
  return {
    rushing,
    rush(entry) {
      const at = queue.indexOf(entry);
      if (at === -1) return;
      const stops = stopsOf(entry.voice());
      if (stops.length === 0) return;
      const request = stops.includes("song") ? STOP_SONG : entry.next();
      // することが無くなっていれば、並んだまま: 前の依頼が通れば、できるかもしれない。
      if (!isRequest(request)) return;
      // 前に並んでいて、送ると、止めた音をまた出すもの。
      const over = queue.slice(0, at).filter(({ voice }) => stops.some((sound) => startsOf(voice()) === sound));
      queue.splice(at, 1);
      rushing.set(entry, send(entry, request, drop(over)));
    },
  };
}
