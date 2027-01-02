// テストのアプリ役が、本物のアプリと同じ形の表示を画面に渡すためのもの: クリップは要約にし、中身は、開いている 1 つだけに付ける
// (Rust の `aoto_ipc::ProjectSummary`。同じになることは summary.test.ts が確かめる)。
//
// 要約にしたクリップは、もとの中身を、画面のコードからは見えないところに持ち続ける。テストは、中身の全部を書いた `clip()` から
// プロジェクトを作り、どれが開いているかだけを選べる。
import { withSentDisk } from "./sentDisk";
import { isNoteClip } from "../logic/clips";
import { soundsIn } from "../logic/lanePoints";
import type { Outcome, SentOutcome } from "../logic/refusal";
import type { ClipRequest } from "../logic/request";
import type {
  Clip,
  ClipId,
  ClipSummary,
  Envelope,
  LineSummary,
  Pad,
  PlacedClipSummary,
  Placement,
  PlacementSummary,
  Project,
  SentView,
  TrackList,
  Track,
  View,
} from "../types";
import { lineOf } from "./linesSent";
import { padsSent } from "./sentPads";
import { sentChanges, sentTime } from "./sentTime";

const CONTENT: unique symbol = Symbol("content");
type Kept<Summary> = Summary & { [CONTENT]: Clip };
const isKept = <Summary extends object>(clip: Summary): clip is Kept<Summary> => CONTENT in clip;
const isSummary = (clip: Clip | ClipSummary): clip is ClipSummary =>
  "notes" in clip ? typeof clip.notes === "number" : !("gain_db" in clip.audio);

export function summaryOf(clip: Clip | ClipSummary): ClipSummary {
  if (isSummary(clip)) return clip;
  const { id, name, launch, length_beats, envelopes } = clip;
  const lines = envelopes?.map(({ target, points }) => ({ target, sounds: soundsIn(points, length_beats) }));
  const common = {
    id,
    changed_at: 0,
    name,
    length_beats,
    launch,
    ...(lines && lines.length > 0 && { envelopes: lines }),
  };
  const kept: Kept<ClipSummary> = isNoteClip(clip)
    ? { ...common, notes: clip.notes.length, [CONTENT]: clip }
    : { ...common, audio: { asset: clip.audio.asset, region: clip.audio.region }, [CONTENT]: clip };
  return kept;
}

/** 中身の全部か、もう要約にしたクリップの並び。 */
export type Clips = readonly (Clip | ClipSummary | null)[];
export const summariesOf = (clips: Clips) => clips.map((clip) => clip && summaryOf(clip));
/** 番号の付いた、スロットの並び。 */
type Slots = Track["clips"];
export const slots = (clips: Clips | Slots): Slots => ("list" in clips ? clips : { at: 0, list: summariesOf(clips) });

/** クリップ `id` だけが、revision `at` で変わったことにしたスロット。 */
export const changedAt = ({ clips }: Pick<Track, "clips">, id: ClipId, at: number): Slots => {
  const mark = (clip: ClipSummary | null) => clip && { ...clip, changed_at: clip.id === id ? at : 0 };
  return slots((clips.list ?? []).map((clip) => mark(clip)));
};

/** 要約 `clip` の、もとの中身 (アプリだけが持っている)。 */
export const wholeOf = (clip: ClipSummary | PlacedClipSummary | null | undefined): Clip | null =>
  clip && isKept(clip) ? clip[CONTENT] : null;
const wholesIn = ({ tracks }: Project): Clip[] =>
  tracks.flatMap(({ clips, song }) =>
    [...(clips.list ?? []).map((clip) => wholeOf(clip)), ...(song?.list ?? []).map(({ clip }) => wholeOf(clip))].filter(
      (clip) => clip !== null,
    ),
  );
export const contentIn = (project: Project, id: ClipId): Clip | undefined =>
  wholesIn(project).find((clip) => clip.id === id);

/** 開いているクリップだけを替えたもの。null なら、何も開いていない。 */
export function opening(project: Project, id: ClipId | null): Project {
  const { open: _, ...rest } = project;
  const open = id === null ? undefined : contentIn(project, id);
  return open === undefined ? rest : { ...rest, open };
}

/** 曲の配置の要約。クリップは、起動の設定を除き、線は先だけ (何も動かさないものは `silent` にも) にしたもの。もう要約なら、そのまま。 */
function placedOf(own: Placement | PlacementSummary): PlacementSummary {
  const { start, end, offset, fade_in = 0, fade_out = 0 } = own;
  if ("changed_at" in own.clip) return { start, end, offset, fade_in, fade_out, clip: own.clip };
  const { launch: _, envelopes, ...rest } = summaryOf(own.clip);
  const targets = (lines: typeof envelopes = []) => lines.map(({ target }) => target);
  const silent = targets(envelopes?.filter(({ sounds }) => !sounds));
  const clip = { ...rest, ...(envelopes && { lines: targets(envelopes) }), ...(silent.length > 0 && { silent }) };
  return { start, end, offset, fade_in, fade_out, clip };
}

/** 要約にする前のトラック。クリップも、曲も、線も、もう要約でもよい。 */
type GivenTrack = Omit<Track, "clips" | "song" | "lines" | "pads"> & {
  clips: Clips | Slots;
  pads?: Pad[] | NonNullable<Track["pads"]>;
  song?: Placement[] | NonNullable<Track["song"]>;
  lines?: (Envelope | LineSummary)[];
};

/** プロジェクトの全体を、画面に渡す形にする。開いているのは、書かなければ、はじめのクリップ。 */
type Given = Omit<Project, "tracks" | "master"> & {
  tracks: GivenTrack[];
  master: Omit<Project["master"], "lines"> & { lines?: (Envelope | LineSummary)[] };
};
export function summarize(whole: Given, open?: ClipId | null): Project {
  const tracks = whole.tracks.map(({ song, lines, pads, ...track }): Track => ({
    ...track,
    ...(lines && { lines: lines.map((line) => lineOf(line)) }),
    clips: slots(track.clips),
    ...padsSent(pads),
    ...(song && {
      song: {
        at: Array.isArray(song) ? 0 : song.at,
        list: (Array.isArray(song) ? song : (song.list ?? [])).map((own) => placedOf(own)),
      },
    }),
  }));
  const { open: _, signatures, tempos, ...bareWhole } = { open: undefined, ...whole };
  const { lines, ...bare } = whole.master;
  const master = { ...bare, ...(lines && { lines: lines.map((line) => lineOf(line)) }) };
  const project = { ...bareWhole, ...sentChanges(signatures, tempos), tracks, master };
  return opening(project, open === undefined ? (wholesIn(project)[0]?.id ?? null) : open);
}

/** アプリが、どれかのクリップの中身を変える。 */
export const withClips = (project: Project, change: (clip: Clip | null, row: number) => Clip | null): Project =>
  summarize(
    {
      ...project,
      tracks: project.tracks.map((track) => ({
        ...track,
        clips: summariesOf((track.clips.list ?? []).map((clip, row) => change(wholeOf(clip), row))),
      })),
    },
    project.open?.id ?? null,
  );

/** 画面が `open` を開いているときに、画面に出る表示。 */
export const windowed = (view: View, open: ClipId | null): View => ({ ...view, project: opening(view.project, open) });

/** アプリ役が、画面に渡した中身の覚え (Rust の `aoto_ipc::Opened` と同じ決まり)。 */
export function createOpened() {
  let seen: { document: string; clips: ReadonlyMap<ClipId, { text: string; changed_at: number }> } | null = null;
  let given: { id: ClipId; changed_at: number } | null = null;
  const numbered = (view: View): View => {
    const before = seen?.document === view.document ? seen.clips : null;
    if (before === null) given = null;
    const clips = new Map<ClipId, { text: string; changed_at: number }>();
    const mark = <Summary extends ClipSummary | PlacedClipSummary>(clip: Summary): Summary => {
      const text = JSON.stringify(wholeOf(clip) ?? { ...clip, changed_at: 0 });
      const old = before?.get(clip.id);
      const changed_at = old?.text === text ? old.changed_at : view.revision;
      clips.set(clip.id, { text, changed_at });
      return { ...clip, changed_at };
    };
    const tracks = view.project.tracks.map((track) => ({
      ...track,
      clips: { ...track.clips, list: (track.clips.list ?? []).map((clip) => clip && mark(clip)) },
      ...(track.song && {
        song: {
          ...track.song,
          placements: track.song.list?.map((own) => ({ ...own, clip: mark(own.clip) })) ?? null,
        },
      }),
    }));
    seen = { document: view.document, clips };
    return { ...view, project: { ...view.project, tracks } };
  };
  const numberOf = (id: ClipId) => seen?.clips.get(id)?.changed_at;
  return {
    /** 画面に渡す表示: 中身は、最後に読まれたクリップが、渡したあとに変わったときだけ付く。 */
    show(view: View): View {
      const shown = numbered(view);
      const now = given === null ? undefined : numberOf(given.id);
      if (given === null || now === undefined || now === given.changed_at) return windowed(shown, null);
      given = { id: given.id, changed_at: now };
      return windowed(shown, given.id);
    },
    /** 画面がクリップ `id` を読んだ答え: その中身を付けた表示。無ければ断る。 */
    read(view: View, id: ClipId | null): Outcome {
      const shown = numbered(view);
      const changed_at = id === null ? undefined : numberOf(id);
      if (id === null || changed_at === undefined)
        return { ok: false, refusal: { kind: "rejected", message: `there is no clip ${id}` } };
      given = { id, changed_at };
      return { ok: true, view: windowed(shown, id) };
    },
  };
}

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

/** 依頼が ID で指すクリップ。 */
export const clipOf = ({ scene }: ClipRequest) => (typeof scene === "object" && "clip" in scene ? scene.clip : null);
