// 少しずつ読む (メモリに入らない) 音のクリップの、テンポを聞く手順。ファイルを読む仕事なので、押すまで始めず、やめられる。
// React にも Tauri にも依存しない。まるごと読み込んである音は、尋ねなくても聞こえる (src/logic/clipTempo.ts)。
import type { ClipTempo, Job, JobId, Project } from "../types";
import { short, tempoDetail, tempoText } from "./clipTempo";
import { clipSoundOf, type SoundClip } from "./clips";
import { foundWhy } from "./foundWhy";
import type { Delivery } from "./outbox";
import type { OutsideRequest } from "./request";
import type { SearchDeps } from "./soundSearch";
import type { WarpAt } from "./warpCommands";

export type LongTempo =
  | { state: "idle" }
  /** 読んでいる。`job` は、始まるまで null。 */
  | { state: "asking"; job: JobId | null }
  | { state: "told"; tempo: ClipTempo }
  | { state: "failed"; text: string; full: string };

export const IDLE: LongTempo = { state: "idle" };

/** 聞いたものを決めるもの。これが替わったら、読むのをやめ、答えも片づける。 */
export const longKey = (project: Project, clip: SoundClip): string =>
  JSON.stringify([clip.id, clipSoundOf(project, clip), clip.audio.region]);

export const hearClip = ({ track, clip }: Pick<WarpAt, "track" | "clip">): OutsideRequest => ({
  op: "clip_tempo",
  track: { id: track },
  scene: { clip },
});

/** 仕事の終わり `delivery` を、出すものにする。 */
function ended(delivery: Delivery): LongTempo {
  if (delivery.sent && delivery.outcome.ok) {
    const tempo = delivery.outcome.view.clip_tempo;
    const text = "答えに、テンポがありません";
    return tempo === undefined ? { state: "failed", text, full: text } : { state: "told", tempo };
  }
  const replaced = delivery.sent && !delivery.outcome.ok && delivery.outcome.refusal.kind === "replaced";
  const why = foundWhy(delivery);
  return { state: "failed", text: replaced ? "ほかの音を読むために、聞くのをやめました" : why.text, full: why.full };
}

interface Deps extends Pick<SearchDeps, "send" | "cancel"> {
  changed: (told: LongTempo) => void;
}

export interface LongAsker {
  start: (at: Pick<WarpAt, "track" | "clip">) => void;
  /** 読んでいればやめ、答えも片づける。まだ始まっていなければ、始まったらすぐにやめる。 */
  stop: () => void;
}

export function createLongAsker({ send, cancel, changed }: Deps): LongAsker {
  /** 何回目の頼みか。前の回への答えは、使わない。 */
  let turn = 0;
  let going: JobId | null = null;
  const stop = () => {
    turn += 1;
    if (going !== null) cancel(going);
    going = null;
    changed(IDLE);
  };
  const ask = async (at: Pick<WarpAt, "track" | "clip">) => {
    const own = turn;
    changed({ state: "asking", job: null });
    const delivery = await send(hearClip(at), true, (job) => {
      if (own !== turn) {
        cancel(job);
        return;
      }
      going = job;
      changed({ state: "asking", job });
    });
    if (own !== turn) return;
    going = null;
    changed(ended(delivery));
  };
  return {
    start: (at) => {
      stop();
      void ask(at);
    },
    stop,
  };
}

/** 出す仕事: アプリの知らせ `reading` が、頼んだものなら、それ。まだ届いていなければ、進み具合のないもの。 */
export const jobOf = (job: JobId, reading: Job | null): Job =>
  reading?.id === job ? reading : { id: job, kind: "tempo", state: "running", done_bytes: 0 };

/** 聞いた長さ (`4 時間`)。 */
const hours = (frames: number, rate: number) => `${short(frames / rate / 3600, 1)} 時間`;

/** 聞こえたテンポの文。途中までしか聞いていなければ、そう言う: ゆれないことも、そこまでのこと。 */
export function longText(tempo: ClipTempo): string {
  const { heard_until: until, span, sample_rate: rate } = tempo;
  const text = tempoText(tempo);
  return until === undefined ? text : `はじめの ${hours(until - span.start, rate)}だけを聞いて、${text}`;
}

/** 半分と倍と、1 拍めから区間の終わりまでの拍の数。 */
export function longDetail(tempo: ClipTempo): string {
  const { estimate, span, sample_rate: rate } = tempo;
  if (estimate.state === "unknown") return tempoDetail(tempo);
  const from = estimate.first_frame ?? span.start;
  const beats = Math.floor(((span.end - from) / rate) * (estimate.bpm / 60));
  return `${tempoDetail(tempo)}。区間の終わりまで、およそ ${beats} 拍`;
}

/** 使うボタンの代わりに出す、使えないわけ。 */
export const NO_WARP = "ワープには、音のまるごとがメモリに要る。この音は入らない";
