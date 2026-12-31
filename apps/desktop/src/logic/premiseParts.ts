// 依頼が当てにしていることの、1 つずつ。どの依頼が何を当てにするかは、src/logic/premise.ts が決める。
import type { Clip, Project, Track } from "../types";
import type { ScreenCommand, SentCommand } from "./action";
import { clipSoundOf, contentOf, isNoteClip, notesOf, placementIn } from "./clips";
import { findHost, hostIdOf } from "./host";
import { pointsAt } from "./lane";
import { laneKey } from "./laneValues";
import { samePoints, type Points } from "./lanePoints";
import { envelopeText } from "./mapWords";
import { insideOf, keyOf } from "./routing";
import { assetOf, samplerOf, soundOf } from "./sampler";

/** 押したときに見ていた中身 (`seen`) と、送る直前の中身 (`now`)。 */
export interface Between {
  seen: Project;
  now: Project;
}

/** 当てにしていることが、送る直前にも成り立つか。 */
type Premise<C> = (command: C, between: Between) => boolean;

interface Id {
  id: number;
}

export const trackIn = (project: Project, { id }: Id): Track | undefined =>
  project.tracks.find((track) => track.id === id);
export const trackThere: Premise<{ track: Id }> = ({ track }, { now }) => trackIn(now, track) !== undefined;
/** チェーンの持ち主: トラックか、マスター (いつもある)。 */
type At = "master" | Id;
export const hostIn = (project: Project, at: At) => findHost(project, hostIdOf(at));
export const deviceThere: Premise<{ track: At; device: Id }> = ({ track, device }, { now }) =>
  hostIn(now, track)?.devices.some(({ id }) => id === device.id) === true;

type InSlot = Pick<Extract<ScreenCommand, { type: "clip_launch" }>, "track" | "scene">;
/** そのスロットのクリップか、ID で指した配置のクリップ。空なら null、スロットも配置も無ければ undefined。 */
function clipIn(project: Project, { track, scene }: InSlot) {
  const at = trackIn(project, track);
  if ("clip" in scene)
    return at?.clips.find((clip) => clip?.id === scene.clip) ?? (at && placementIn(at, scene.clip)?.clip);
  return at?.clips[project.scenes.findIndex(({ id }) => id === scene.id)];
}
/** そのスロットのクリップの中身。空のスロットか、中身を持っていないなら null。 */
function contentIn(project: Project, at: InSlot): Clip | null {
  const clip = clipIn(project, at);
  return clip ? contentOf(project, clip.id) : null;
}

const notesIn = (project: Project, at: InSlot) => {
  const clip = contentIn(project, at);
  return clip ? notesOf(clip) : [];
};
/** スロットにあるものが、見ていたものと同じ。 */
export const sameClip: Premise<InSlot> = (at, { seen, now }) => {
  const clip = clipIn(now, at);
  return clip !== undefined && clip?.id === clipIn(seen, at)?.id;
};
/** クリップを置く先のスロットが、見ていたまま。 */
export const sameTarget: Premise<{ to_track: Id; to_scene: Id }> = ({ to_track: track, to_scene: scene }, between) =>
  sameClip({ track, scene }, between);
/** そのノートを見ていて、まだある。 */
export const noteThere: Premise<InSlot & { note: Id }> = (at, { seen, now }) =>
  [seen, now].every((project) => notesIn(project, at).some(({ id }) => id === at.note.id));
/** 消えるのは、見ていたノートだけ。中身をどちらかでも持っていなければ、そうだとは言えない。 */
export const onlySeenNotes: Premise<InSlot> = (at, { seen, now }) => {
  if (contentIn(seen, at) === null || contentIn(now, at) === null) return false;
  const drawn = new Set(notesIn(seen, at).map(({ id }) => id));
  return notesIn(now, at).every(({ id }) => drawn.has(id));
};

const lfoThere: Premise<{ track: At; lfo: Id }> = ({ track, lfo }, { now }) =>
  (track === "master" ? now.master : trackIn(now, track))?.lfos?.some(({ id }) => id === lfo.id) === true;

type OnLine = InSlot & Pick<Extract<ScreenCommand, { type: "envelope_clear" }>, "target">;
const lineIn = (project: Project, at: OnLine) => pointsAt(contentIn(project, at), envelopeText(at.target));
/** 線のあるクリップの中身を、どちらでも持っている。持っていなければ、見ていたままだとは言えない。 */
const known: Premise<OnLine> = (at, { seen, now }) => contentIn(seen, at) !== null && contentIn(now, at) !== null;
/** エンベロープの点の並びが、見ていたまま (どちらにも無いなら、無いまま)。 */
const sameLine: Premise<OnLine> = (at, { seen, now }) => samePoints(lineIn(now, at), lineIn(seen, at));
/** 拍 `beat` にある点が、見ていたまま (どちらにも無いなら、無いまま)。 */
const samePointAt = (at: OnLine, beat: number, { seen, now }: Between): boolean => {
  const own = (project: Project) => lineIn(project, at).filter((point) => point.beat === beat);
  return samePoints(own(now), own(seen));
};

/** エンベロープと LFO の Command。LFO は ID で指すので、まだあれば足りる。点は番号で指すので、並びが見ていたままでなければ、別の点を指す。拍で指すものは、その拍が見ていたままなら足りる。 */
export type LineCommand = Extract<SentCommand, { type: `envelope_${string}` | `lfo_${string}` }>;
type PointCommand = Exclude<LineCommand, { type: "envelope_arm" | "envelope_resume" | `lfo_${string}` }>;
export const isLine = (command: SentCommand): command is LineCommand => /^(?:envelope|lfo)_/u.test(command.type);
export function holdsLine(command: LineCommand, between: Between): boolean {
  if (command.type === "envelope_arm") return true;
  if (command.type === "lfo_add") return hostIn(between.now, command.track) !== undefined;
  if ("lfo" in command) return lfoThere(command, between);
  if (command.type !== "envelope_resume") return holdsPoints(command, between);
  return command.scope.type === "all" || findHost(between.now, hostIdOf(command.scope.track)) !== undefined;
}
function holdsPoints(command: PointCommand, between: Between): boolean {
  const { track, scene, target } = command;
  if (scene === "song") return holdsSongLine(command, { track, target }, between);
  if (track === "master") return false;
  const at = { track, scene, target };
  // 短くなったクリップでは、見えない点に触ってしまう。消すのは、線ごとなので、長さによらない。
  const [now, seen] = [between.now, between.seen].map((project) => clipIn(project, at)?.length_beats);
  return (
    sameClip(at, between) &&
    known(at, between) &&
    (command.type === "envelope_clear" || now === seen) &&
    (command.type === "envelope_set_point" ? samePointAt(at, command.point.beat, between) : sameLine(at, between))
  );
}

type OnSong = Pick<PointCommand, "track" | "target">;
/** 曲の時間の線の点。持ち主が無いか、線の点が画面に無ければ null: 見ていたままだとは言えない。 */
const songPoints = (project: Project, { track, target }: OnSong) => {
  const name = envelopeText(target);
  const own = track === "master" ? project.master : trackIn(project, track);
  if (own === undefined) return null;
  if (own.lines?.some((line) => laneKey(line.target) === name) !== true) return [];
  const { open_line: open } = project;
  return open?.track === hostIdOf(track) && laneKey(open.line.target) === name ? open.line.points : null;
};
function holdsSongLine(command: PointCommand, at: OnSong, { seen, now }: Between): boolean {
  const [mine, own] = [songPoints(seen, at), songPoints(now, at)];
  if (mine === null || own === null) return false;
  if (command.type !== "envelope_set_point") return samePoints(mine, own);
  const there = (points: Points) => points.filter(({ beat }) => beat === command.point.beat);
  return samePoints(there(mine), there(own));
}

/** 見ていたオーディオクリップが、まだ同じ音声ファイルの同じ中身を鳴らす。フレームの番号は、その中でだけ意味がある。 */
export const sameClipSound: Premise<InSlot> = (at, { seen, now }) => {
  const sound = clipSoundOf(now, clipIn(now, at));
  return sound !== null && sound === clipSoundOf(seen, clipIn(seen, at));
};

/** ワープの操作。マーカーの場所も、もとのテンポも、見ていた音の中でだけ意味がある。 */
type WarpCommand = Extract<
  SentCommand,
  { type: `clip_set_warp${string}` | "clip_scale_warp" | `warp_marker_${string}` }
>;
const isWarp = (command: SentCommand): command is WarpCommand => command.type.includes("warp");
const holdsWarp = (command: WarpCommand, between: Between) =>
  sameClip(command, between) &&
  sameClipSound(command, between) &&
  (command.type !== "clip_set_warp_bars" || sameLength(command, between));
/** 「この区間は 2 小節」と打つあいだに、区間も拍子も変わっていない。 */
const sameLength: Premise<InSlot> = (at, { seen, now }) => {
  const [mine, own] = [seen, now].map((project) => {
    const clip = clipIn(project, at);
    const { numerator, denominator } = project.transport.time_signature;
    return clip && !isNoteClip(clip) ? [clip.audio.region.start, clip.audio.region.end, numerator, denominator] : [];
  });
  return own?.every((part, index) => part === mine?.[index]) === true;
};

export const sceneThere: Premise<{ scene: Id }> = ({ scene }, { now }) => now.scenes.some(({ id }) => id === scene.id);

/** エンベロープとワープ。当てにしていることが、種類ごとではなく、まとめて決まる。 */
export type ApartCommand = LineCommand | WarpCommand;
export const isApart = (command: SentCommand): command is ApartCommand => isLine(command) || isWarp(command);
export function holdsApart(command: ApartCommand, between: Between): boolean {
  return isLine(command) ? holdsLine(command, between) : holdsWarp(command, between);
}

const sendIn = (project: Project, track: Id, to: Id) =>
  trackIn(project, track)?.sends.find((send) => send.to === to.id);
export const sendThere: Premise<{ track: Id; to: Id }> = ({ track, to }, { now }) =>
  sendIn(now, track, to) !== undefined;

export const mappingThere: Premise<{ mapping: Id }> = ({ mapping }, { now }) =>
  now.mappings?.some(({ id }) => id === mapping.id) === true;

const fileOf = (project: Project, { id }: Id) => assetOf(project, id)?.source.content.sha256;

/** サンプラーの音が、見ていたもの (同じデバイスの、同じ音声ファイルの、同じ中身)。 */
export const sameSound: Premise<{ track: At }> = ({ track }, { seen, now }) =>
  soundOf(now, hostIdOf(track)) === soundOf(seen, hostIdOf(track));

/** 見ていたサンプラーが、まだサンプラーとして鳴る (音を選ぶと、ほかの音源はサンプラーに替わってしまう)。 */
export const sameSampler: Premise<{ track: Id }> = ({ track }, { seen, now }) => {
  const sampler = samplerOf(now, track.id);
  return sampler !== null && sampler.id === samplerOf(seen, track.id)?.id;
};
const tableIn = (project: Project, track: Id) =>
  trackIn(project, track)?.devices.find((device) => device.kind === "instrument")?.table;

/** 覚えている表 (音声ファイル) が、見ていたもの。 */
export const sameTable: Premise<{ track: Id }> = ({ track }, { seen, now }) =>
  tableIn(now, track) === tableIn(seen, track);

const instrumentIn = (project: Project, track: Id) =>
  trackIn(project, track)?.devices.find((device) => device.kind === "instrument")?.instrument;
/** トラックの音源の種類が、見ていたまま。 */
export const sameInstrument: Premise<{ track: Id }> = ({ track }, { seen, now }) => {
  const instrument = instrumentIn(now, track);
  return instrument !== undefined && instrument === instrumentIn(seen, track);
};
/** そのドラムのパッドがまだあり、音源も、選んである音も、見ていたまま。 */
export const samePad: Premise<{ track: Id; pad: Id }> = ({ track, pad }, between) => {
  const own = (project: Project) => trackIn(project, track)?.pads?.find(({ id }) => id === pad.id);
  const found = own(between.now);
  return found !== undefined && found.sample === own(between.seen)?.sample && sameInstrument({ track }, between);
};
/** 音声ファイルが、まだあり、中身も見ていたもの。 */
export const sameAsset: Premise<{ asset: Id }> = ({ asset }, { seen, now }) => {
  const content = fileOf(now, asset);
  return content !== undefined && content === fileOf(seen, asset);
};

/** 一緒に消える中身。 */
export const members = (project: Project, { id }: Id) => keyOf(insideOf(project.tracks, id).map(({ track }) => track));
const trackLine = ({ tracks }: Project): string => tracks.map(({ id }) => id).join();
/** トラックの並びと、`track` と一緒に動く中身が、見ていたまま。 */
export function samePlace({ track }: { track: Id }, { seen, now }: Between): boolean {
  return trackLine(now) === trackLine(seen) && members(now, track) === members(seen, track);
}

/** 見ていたセンドの量を変えるなら、まだある。無かったところに足すなら、まだ無い。 */
export const sameSend: Premise<{ track: Id; to: Id }> = (at, between) =>
  trackThere(at, between) &&
  trackIn(between.now, at.to) !== undefined &&
  sendThere(at, between) === sendThere(at, { seen: between.seen, now: between.seen });
