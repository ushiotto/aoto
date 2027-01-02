// アプリ役が画面に渡す、トラックの並び (スロット、曲の配置、ドラムのパッド)。
import type { Outcome, SentOutcome } from "../logic/refusal";
import type { SentView, TrackList, View } from "../types";
import { withSentDisk } from "./sentDisk";
import { sentTime } from "./sentTime";

/** 1 つの並びの、番号と中身。 */
type Numbered = ReadonlyMap<string, { at: number; text: string }>;
/**
 * アプリ役が、画面に渡した並びの覚え (Rust の `aoto_ipc::Opened` と同じ決まり): トラックの並びは、変わったときと、いまの状態を読んだ答え
 * (`all`) にだけ付く。
 */
export function createSentLists() {
  let given: Numbered = new Map();
  let of = "";
  const send = (view: View, all = false): SentView => {
    const before: Numbered = of === view.document ? given : new Map();
    const now = new Map<string, { at: number; text: string }>();
    const told = <T>(name: string, { list }: { list: T[] | null }): TrackList<T> => {
      const text = JSON.stringify(list);
      const old = before.get(name);
      const same = old?.text === text;
      const at = same ? old.at : Math.max(view.revision, (old?.at ?? -1) + 1);
      now.set(name, { at, text });
      return list !== null && (all || !same) ? { at, list } : { at };
    };
    of = view.document;
    const tracks = view.project.tracks.map(({ clips, song, pads, ...track }) => ({
      ...track,
      clips: told(`${track.id} clips`, clips),
      ...(song && { song: told(`${track.id} song`, song) }),
      ...(pads && { pads: told(`${track.id} pads`, pads) }),
    }));
    given = now;
    const { project, ...rest } = withSentDisk(view);
    const { assets, ...parts } = project;
    // アプリの答えの並びは、いつも新しい。
    return {
      ...rest,
      project: { ...parts, ...sentTime(project), tracks, ...(assets && { assets: [...assets] }) },
    };
  };
  return {
    send,
    answer: (outcome: Outcome, all = false): SentOutcome =>
      outcome.ok ? { ok: true, view: send(outcome.view, all) } : outcome,
  };
}
