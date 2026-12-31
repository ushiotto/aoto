// 録音の、いまの進みと結果。どれが新しいかと、画面に出す言葉。React にも Tauri にも依存しない。
//
// 録音がどこまで進んだかを決めるのは、アプリ (crates/aoto-app/src/recording.rs)。画面は、届いたものを出すだけで、推し量らない。
import type { Recording, RecordingChange, RecordState, View } from "../types";
import type { StopRequest } from "./request";
import { compareSeen } from "./viewOrder";

/** 録音が進んだ・終わったという知らせと、読んだ結果の片づけ。 */
export type RecordingNotice = { kind: "recording"; change: RecordingChange } | { kind: "put_away"; take: string };

/** ある時点の録音の状態: 表示か、アプリからの知らせに入っている。 */
export type Heard = Pick<View, keyof RecordingChange>;

/** 録音の進む順。戻らない。 */
const STEPS: readonly RecordState[] = ["opening", "waiting", "recording", "finishing", "publishing"];

/** 同じ録音の、`now` より進んだところか。通し番号が同じあいだに変わるのは、これだけ。 */
const isFurther = (incoming: Recording, now: Recording): boolean => {
  if (incoming.take !== now.take) return false;
  const [arrived, shown] = [STEPS.indexOf(incoming.state), STEPS.indexOf(now.state)];
  return arrived > shown || (arrived === shown && incoming.frames > now.frames);
};

/**
 * 届いた表示か知らせ `incoming` で、録音の状態を新しくする。答えと知らせは、起きた順に届くとは限らない: 通し番号の古いものは採らず、
 * 同じ番号なら、進んだほうを採る。
 */
export function hearRecording(heard: Heard | null, incoming: Heard): Heard {
  if (heard !== null) {
    const order = compareSeen(incoming, heard);
    if (order === null || order < 0) return heard;
    if (order === 0) {
      const { recording: arrived } = incoming;
      const { recording: shown } = heard;
      if (arrived === undefined || shown === undefined || !isFurther(arrived, shown)) return heard;
    }
  }
  const { document, sequence, recording, take } = incoming;
  return { document, sequence, ...(recording && { recording }), ...(take && { take }) };
}

/** 表示の録音のところを、いちばん新しいものにする。もうそうなっていれば、同じ表示を返す。 */
export function withRecording(view: View | null, heard: Heard | null): View | null {
  if (view === null || heard === null) return view;
  if (view.recording === heard.recording && view.take === heard.take) return view;
  const { recording: _recording, take: _take, ...rest } = view;
  return {
    ...rest,
    ...(heard.recording && { recording: heard.recording }),
    ...(heard.take && { take: heard.take }),
  };
}

/** 録音を始められない理由。始めてよければ null。 */
export function whyNotRecording({ recording, song_recording: performing }: View): string | null {
  if (recording !== undefined) return "もう録音しています。先に終えてください";
  return performing === undefined
    ? null
    : "演奏を曲に録っているあいだは、録音できません。先に「曲に録る」を終えてください";
}

/**
 * 進んでいる録音を終える依頼。前提は、見ていたテイクと文書だけ: 続けて編集していても、だれかが編集していても、終えられる。
 * 届くまでにそのテイクが終わって、別の録音が始まっていたら、アプリが断る (見ていない録音は切らない)。
 */
export const stopRequest = ({ take, document }: Pick<Recording, "take" | "document">): StopRequest => ({
  op: "record_stop",
  take,
  expected_document: document,
});

/** 出している表示と、それより新しい録音の知らせ (無ければ null)。 */
interface Drawn {
  view: View | null;
  heard: Heard | null;
}

/**
 * 出来事のあとの表示 `view` の、録音のところを新しくする。`before` は、出来事の前に出していたもの。`told` は、出来事が運んできたもの
 * (表示か知らせ。無ければ null)。返す `heard` は、表示が追いつくまで取っておくもの。
 */
export function recordingAfter(before: Drawn, view: View | null, told: Heard | null): Drawn {
  const known = before.heard ?? before.view;
  const newest = told === null ? known : hearRecording(known, told);
  const drawn = withRecording(view, newest);
  const ahead = newest !== null && (drawn === null || (compareSeen(newest, drawn) ?? 0) > 0);
  return { view: drawn, heard: ahead ? newest : null };
}
