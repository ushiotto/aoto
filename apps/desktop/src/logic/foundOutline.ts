// 選んだ音の、波形の絵を読み、そのあとでテンポを読む手順。React にも Tauri にも依存しない。
//
// アプリが答えるのは、いつも最後の頼み (`sound_outline` か `sound_tempo`): 新しい頼みは、どちらの種類でも、前の頼みに代わる。画面も同じに、最後に選んだ音だけを持つ。
// 速く選び替えても頼みを並べない: 前の頼みが始まる (仕事の名前が分かる) まで、次を送らず、そのときに選んでいる音だけを頼む。
import type { JobId, SoundEntry, SoundOutline, SoundTempo } from "../types";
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

/** 選んだ音のテンポ。絵が出てから読む。 */
export type FoundTempo =
  | { state: "asking" }
  /** 絵を読めなかったので、尋ねていない。わけは、絵が言う。 */
  | { state: "unasked" }
  | { state: "told"; tempo: SoundTempo }
  | { state: "failed"; why: FoundWhy };

interface Deps extends Pick<SearchDeps, "send" | "cancel"> {
  /** `sound` の絵が変わった。 */
  changed: (wave: FoundWave, sound: Sound) => void;
  /** `sound` のテンポが変わった。 */
  heard: (tempo: FoundTempo, sound: Sound) => void;
}

export interface FoundOutline {
  /** この音の絵が要る。null なら、もう要らない。 */
  want: (sound: Sound | null) => void;
  /** もう 1 度読む。 */
  again: () => void;
}

/** 読む順の、1 つずつの頼み。 */
const STEPS = {
  wave: ({ path, seen }: Sound): OutsideRequest => ({ op: "sound_outline", path, seen }),
  tempo: ({ path, seen }: Sound): OutsideRequest => ({ op: "sound_tempo", path, seen }),
};

const unread = (text: string): { state: "failed"; why: FoundWhy } => ({
  state: "failed",
  why: { text, full: text, lost: false },
});

/** 答えのなかった頼み。CLI からの頼みが代わりに読まれたのなら、誤りではない。 */
function failed(delivery: Delivery, what: string): { state: "failed"; why: FoundWhy } {
  const replaced = delivery.sent && !delivery.outcome.ok && delivery.outcome.refusal.kind === "replaced";
  return replaced ? unread(`${what}は、まだ読んでいません`) : { state: "failed", why: foundWhy(delivery) };
}

function waveOf(delivery: Delivery): FoundWave {
  if (!delivery.sent || !delivery.outcome.ok) return failed(delivery, "波形");
  const outline = delivery.outcome.view.sounds?.outline;
  return outline === undefined ? unread("答えに、波形がありません") : { state: "drawn", points: outline.points };
}

function tempoOf(delivery: Delivery): FoundTempo {
  if (!delivery.sent || !delivery.outcome.ok) return failed(delivery, "テンポ");
  const tempo = delivery.outcome.view.sounds?.tempo;
  return tempo === undefined ? unread("答えに、テンポがありません") : { state: "told", tempo };
}

export function createFoundOutline({ send, cancel, changed, heard }: Deps): FoundOutline {
  let wanted: Sound | null = null;
  let step: keyof typeof STEPS = "wave";
  /** 何回目の頼みか。前の回への答えは、使わない。 */
  let turn = 0;
  /** 送って、まだ始まっていないか。 */
  let beginning = false;
  let going: JobId | null = null;

  const ask = async (): Promise<void> => {
    if (wanted === null || beginning) return;
    const own = turn;
    const sound = wanted;
    const asked = step;
    beginning = true;
    const sent = { begun: false };
    const delivery = await send(STEPS[asked](sound), true, (job) => {
      sent.begun = true;
      beginning = false;
      if (own === turn) going = job;
      else if (wanted === null) cancel(job);
      else void ask();
    });
    if (own === turn) {
      going = null;
      beginning = false;
      if (asked === "tempo") {
        heard(tempoOf(delivery), sound);
        return;
      }
      const wave = waveOf(delivery);
      changed(wave, sound);
      if (wave.state !== "drawn") {
        heard({ state: "unasked" }, sound);
        return;
      }
      step = "tempo";
      void ask();
    } else if (!sent.begun) {
      beginning = false;
      void ask();
    }
  };

  const want = (sound: Sound | null) => {
    wanted = sound;
    step = "wave";
    turn += 1;
    if (sound === null) {
      if (going !== null) cancel(going);
    } else {
      changed({ state: "asking" }, sound);
      heard({ state: "asking" }, sound);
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
