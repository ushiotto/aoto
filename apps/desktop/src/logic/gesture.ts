// つまみを続けて動かしたときに、Undo 1 回で動かす前に戻れるようにする「ジェスチャー」の合言葉。DOM にも時計にも依存しない。
// アプリは、同じ合言葉で続けた同じものの値の書き換えを、履歴の 1 段にまとめる (crates/aoto-core/src/history.rs)。
import type { Command, DocumentId } from "../types";
import type { Believed } from "./request";

/** これより間が空いたら、同じつまみでも別のジェスチャーにする (ミリ秒)。 */
export const GESTURE_WINDOW_MS = 800;

/** 続いているジェスチャー。 */
export interface Gesture {
  /** アプリに送る合言葉。 */
  key: string;
  /** 動かしているもの ({@link gestureTarget})。 */
  target: string;
  /** 始めたときの文書。文書が替わったら、同じつまみでも続きにしない。 */
  document: DocumentId;
  /** 最後に動かした時刻 (ミリ秒)。 */
  at: number;
}

/**
 * 続けて動かすと 1 つにまとまる操作か。まとまるのは、− / ＋ で少しずつ動かす値だけ。
 * 足す・消す・名前を付ける・種類を選ぶ操作は 1 回が 1 段。Undo / Redo と再生には、合言葉を付けられない (アプリが断る)。
 * Command を足したら、ここで選ぶ (選ぶまで型が通らない)。
 */
export const STEPPED: Readonly<Record<Command["type"], boolean>> = {
  tempo_set: true,
  track_set_gain: true,
  track_set_drive: true,
  track_set_crush_bits: true,
  track_set_crush_rate: true,
  track_set_cutoff: true,
  track_set_resonance: true,
  track_add: false,
  track_remove: false,
  track_rename: false,
  track_set_instrument: false,
  track_set_distortion: false,
  track_set_filter: false,
  track_stop: false,
  scene_add: false,
  scene_launch: false,
  clip_set: false,
  clip_clear: false,
  clip_set_length: false,
  clip_launch: false,
  note_add: false,
  note_remove: false,
  note_move: false,
  note_set_length: false,
  note_set_velocity: false,
  notes_clear: false,
  undo: false,
  redo: false,
};

/**
 * 続けて動かすと 1 つにまとまる操作なら、その対象 (「テンポ」「ID 7 のトラックの Gain」)。まとまらない操作は null。
 * トラックは、画面が送る ID (`id:7`) でも、番号 (`2`) でも、指されたとおりに書く。
 */
export function gestureTarget(command: Command): string | null {
  if (!STEPPED[command.type]) return null;
  if (!("track" in command)) return "tempo";
  const track = typeof command.track === "number" ? String(command.track) : `id:${command.track.id}`;
  return `${command.type}:${track}`;
}

/**
 * `command` を送るときのジェスチャー。まとまらない操作なら null (続いていたジェスチャーも終わる)。
 * `seen` は、操作したときに画面に出ていた文書と revision。
 *
 * 直前と同じ対象を、同じ文書で、{@link GESTURE_WINDOW_MS} 以内に動かしたなら、同じ合言葉を続ける。そうでなければ新しい合言葉にする。
 * 合言葉は「対象:始めたときの revision」。revision は編集のたびに増えて戻らないので、同じ文書の前のジェスチャー
 * (開いたファイルに残っていたものも含む) と同じ合言葉にはならない。
 *
 * 文書が替わったら (画面からでも、CLI の `aoto --live new / open` でも)、続きにしない: 替わった先の文書の revision が
 * たまたま同じでも、前の文書で始めたジェスチャーの合言葉は使わない。依頼そのものにも文書の名前が前提として付くので
 * (src/logic/request.ts)、前の文書への依頼が、替わった先に当たることもない。
 *
 * 保存・開く・新規が成功したら、呼ぶ側は `previous` を null にする (hooks/useSession.ts)。保存は revision を進めないが、
 * 切ったあとの合言葉は「いまの revision」から始まるので、保存の前のジェスチャー (それより前の revision から始まった) とは別になる。
 */
export function nextGesture(previous: Gesture | null, command: Command, seen: Believed, now: number): Gesture | null {
  const target = gestureTarget(command);
  if (target === null) return null;
  const continues =
    previous?.target === target && previous.document === seen.document && now - previous.at <= GESTURE_WINDOW_MS;
  return { key: continues ? previous.key : `${target}:${seen.revision}`, target, document: seen.document, at: now };
}
