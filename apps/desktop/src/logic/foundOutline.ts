// 選んだ音の、波形の絵を読む手順。React にも Tauri にも依存しない。
//
// アプリが答えるのは、いつも最後の頼み (`sound_outline`): 新しい頼みは、前の頼みに代わる。画面も同じに、最後に選んだ音だけを持つ。
// 速く選び替えても頼みを並べない: 前の頼みが始まる (仕事の名前が分かる) まで、次を送らず、そのときに選んでいる音だけを頼む。
import type { JobId, SoundEntry, SoundOutline } from "../types";
import type { Delivery } from "./outbox";
import { foundWhy, type FoundWhy } from "./foundWhy";
import type { OutsideRequest } from "./request";
import type { SearchDeps } from "./soundSearch";

type Sound = Pick<SoundEntry, "path" | "seen">;

export type FoundWave =
  | { state: "asking" }
  | { state: "drawn"; points: SoundOutline["points"] }
  /** 読めなかった。 */
  | { state: "failed"; why: FoundWhy };

interface Deps extends Pick<SearchDeps, "send" | "cancel"> {
  /** `sound` の絵が変わった。 */
  changed: (wave: FoundWave, sound: Sound) => void;
}

export interface FoundOutline {
  /** この音の絵が要る。null なら、もう要らない。 */
  want: (sound: Sound | null) => void;
  /** もう 1 度読む。 */
  again: () => void;
}

const outlineRequest = ({ path, seen }: Sound): OutsideRequest => ({ op: "sound_outline", path, seen });

const unread = (text: string): FoundWave => ({ state: "failed", why: { text, full: text, lost: false } });

function waveOf(delivery: Delivery, path: string): FoundWave {
  if (delivery.sent && delivery.outcome.ok) {
    const outline = delivery.outcome.view.sounds?.outline;
    return outline === undefined ? unread("答えに、波形がありません") : { state: "drawn", points: outline.points };
  }
  // CLI からの頼みが、代わりに読まれた。誤りではない。
  const replaced = delivery.sent && !delivery.outcome.ok && delivery.outcome.refusal.kind === "replaced";
  return replaced ? unread("波形は、まだ読んでいません") : { state: "failed", why: foundWhy(delivery, path) };
}

export function createFoundOutline({ send, cancel, changed }: Deps): FoundOutline {
  let wanted: Sound | null = null;
  /** 何回目の頼みか。前の回への答えは、使わない。 */
  let turn = 0;
  /** 送って、まだ始まっていないか。 */
  let beginning = false;
  let going: JobId | null = null;

  const ask = async (): Promise<void> => {
    if (wanted === null || beginning) return;
    const own = turn;
    const sound = wanted;
    beginning = true;
    const sent = { begun: false };
    const delivery = await send(outlineRequest(sound), true, (job) => {
      sent.begun = true;
      beginning = false;
      if (own === turn) going = job;
      else if (wanted === null) cancel(job);
      else void ask();
    });
    if (own === turn) {
      going = null;
      beginning = false;
      changed(waveOf(delivery, sound.path), sound);
    } else if (!sent.begun) {
      beginning = false;
      void ask();
    }
  };

  const want = (sound: Sound | null) => {
    wanted = sound;
    turn += 1;
    if (sound === null) {
      if (going !== null) cancel(going);
    } else {
      changed({ state: "asking" }, sound);
      void ask();
    }
    going = null;
  };

  return {
    want,
    again: () => {
      want(wanted);
    },
  };
}
