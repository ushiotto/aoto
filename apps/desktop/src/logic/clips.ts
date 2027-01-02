// クリップの中身 (ノートか、オーディオか) と、それを置けるトラック。DOM に依存しない。
import type {
  Asset,
  AudioClip,
  Clip,
  ClipId,
  ClipSummary,
  Note,
  PlacedClipSummary,
  PlacementSummary,
  Project,
  TimeSignature,
  Track,
} from "../types";
import type { Intent } from "./action";
import { assetOf, formatText } from "./sampler";
import { meterOf, signatureAt } from "./timed";

/** ノートのクリップ。 */
export type NoteClip = Extract<Clip, { notes: Note[] }>;
/** オーディオクリップ。 */
export type SoundClip = Exclude<Clip, NoteClip>;

/** 中身の全部か、要約の、どちらか。 */
type AnyClip = Clip | ClipSummary | PlacedClipSummary;

export const isNoteClip = <T extends AnyClip>(clip: T): clip is Extract<T, { notes: unknown }> => "notes" in clip;

/** クリップのノート。オーディオクリップには、ない。 */
export const notesOf = (clip: Clip): readonly Note[] => (isNoteClip(clip) ? clip.notes : []);

/** クリップを置けるトラックか (Rust の `TrackRole::has_clips`)。リターンとグループには、スロットがない。 */
export const hasClips = ({ role }: Pick<Track, "role">): boolean => role === "track" || role === "audio";

/** ノートのクリップを置けるトラックか。音源のあるトラックだけ。 */
export const takesNotes = ({ role }: Pick<Track, "role">): boolean => role === "track";

/** 入力の音を聞けるトラックか (音声を録るトラック)。 */
export const hearsInput = ({ role }: Pick<Track, "role">): boolean => role === "audio";

/** トラックのスロットのクリップを、シーンの順に。まだ分からなければ、空の並び: どのクリップも見つからない。空のスロットと分けるなら {@link knowsSlots}。 */
export const clipsOf = ({ clips }: Pick<Track, "clips">): readonly (ClipSummary | null)[] => clips.list ?? [];
/** スロットの中身が分かっているか。分からないあいだは、起動も、上書きも、消すこともさせない。 */
export const knowsSlots = ({ clips }: Pick<Track, "clips">): boolean => clips.list !== null;

/** トラックの曲に置いてある、クリップ `id` の配置。無いか、曲の並びがまだ届いていなければ undefined。 */
export const placementIn = ({ song }: Track, id: ClipId): PlacementSummary | undefined =>
  song?.list?.find(({ clip }) => clip.id === id);

/** クリップ `id` (要約) と、いまあるトラック。スロットのものも、曲に置いたものも。もう無ければ null。 */
export function clipIn(project: Project, id: ClipId): { track: Track; clip: ClipSummary | PlacedClipSummary } | null {
  for (const track of project.tracks) {
    const clip = clipsOf(track).find((one) => one?.id === id) ?? placementIn(track, id)?.clip;
    if (clip) return { track, clip };
  }
  return null;
}

/** クリップ `id` の中身。`project` が持っている中身が、このクリップのものでなければ null (src/logic/openClip.ts)。 */
export const contentOf = ({ open }: Project, id: ClipId): Clip | null => (open?.id === id ? open : null);

/** オーディオクリップ `id` の中身と、そのトラックと音声ファイル。もう無い・ノートのクリップ・中身を持っていないなら null。 */
export function soundClipIn(project: Project, id: ClipId): { track: Track; clip: SoundClip; asset: Asset } | null {
  const track = clipIn(project, id)?.track;
  const clip = contentOf(project, id);
  if (track === undefined || clip === null || isNoteClip(clip)) return null;
  const asset = assetOf(project, clip.audio.asset);
  return asset && { track, clip, asset };
}

/** クリップ `id` の小節を数える拍子: 曲に置いたものは、置いたところの拍子。スロットのものは、曲の頭の拍子。 */
export function signatureOf(project: Project, id: ClipId): TimeSignature {
  const track = clipIn(project, id)?.track;
  return signatureAt(meterOf(project), (track && placementIn(track, id)?.start) ?? 0);
}

/** 「この区間は 2 小節」が当てにするもの: 区間と、クリップの小節の拍子 ({@link signatureOf})。 */
export function barsRead(project: Project, id: ClipId, { region }: Pick<AudioClip, "region">): readonly number[] {
  const { numerator, denominator } = signatureOf(project, id);
  return [region.start, region.end, numerator, denominator];
}

/** オーディオクリップが鳴らす音の名前: どの音声ファイルの、どの中身か。ノートのクリップなら null。 */
export function clipSoundOf(project: Project, clip: AnyClip | null | undefined): string | null {
  if (!clip || isNoteClip(clip)) return null;
  const asset = assetOf(project, clip.audio.asset);
  return asset && `${asset.id} ${asset.source.content.sha256}`;
}

/**
 * くり返しを入れる・切る。続けて押せば、そのたびに替わる。`seen` は、押したときに見ていた音 ({@link clipSoundOf}): 送る直前に別の音に
 * なっていたら、送らない。
 */
export const toggleClipLoop =
  (id: ClipId, seen: string | null): Intent =>
  (project) => {
    const found = soundClipIn(project, id);
    if (found === null || clipSoundOf(project, found.clip) !== seen) return null;
    const { track, clip } = found;
    const enabled = !clip.audio.looping;
    return { type: "clip_set_loop_enabled", track: { id: track.id }, scene: { clip: clip.id }, enabled };
  };

/**
 * オーディオクリップの音と、鳴らす区間 (ファイルの長さを 1 とする)。ノートのクリップ・空・区間がファイルの外 (鳴らない) なら null。
 */
export function soundPart(project: Project, clip: AnyClip | null): { asset: Asset; from: number; to: number } | null {
  if (clip === null || isNoteClip(clip)) return null;
  const asset = assetOf(project, clip.audio.asset);
  const { start, end } = clip.audio.region;
  if (asset === null || start >= asset.source.frames) return null;
  const { frames } = asset.source;
  return { asset, from: start / frames, to: Math.min(1, end / frames) };
}

/** オーディオクリップの説明 (`8 拍 · break.wav · 1.5 s · 48 kHz · ステレオ`)。 */
export function clipSoundText(project: Project, clip: SoundClip): string {
  const asset = assetOf(project, clip.audio.asset);
  const sound = asset ? [asset.source.name, formatText(asset.source)] : [];
  return [`${clip.length_beats} 拍`, ...sound].join(" · ");
}
