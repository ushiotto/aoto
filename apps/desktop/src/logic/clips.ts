// クリップの中身 (ノートか、オーディオか) と、それを置けるトラック。DOM に依存しない。
import type { Clip, Note, Project, Track } from "../types";
import { assetOf, formatText } from "./sampler";

/** ノートのクリップ。 */
export type NoteClip = Extract<Clip, { notes: Note[] }>;
/** オーディオクリップ。 */
export type SoundClip = Exclude<Clip, NoteClip>;

export const isNoteClip = (clip: Clip): clip is NoteClip => "notes" in clip;

/** クリップのノート。オーディオクリップには、ない。 */
export const notesOf = (clip: Clip): readonly Note[] => (isNoteClip(clip) ? clip.notes : []);

/** クリップを置けるトラックか (Rust の `TrackRole::has_clips`)。リターンとグループには、スロットがない。 */
export const hasClips = ({ role }: Pick<Track, "role">): boolean => role === "track" || role === "audio";

/** ノートのクリップを置けるトラックか。音源のあるトラックだけ。 */
export const takesNotes = ({ role }: Pick<Track, "role">): boolean => role === "track";

/** オーディオクリップが鳴らす音の名前: どの音声ファイルの、どの中身か。ノートのクリップなら null。 */
export function clipSoundOf(project: Project, clip: Clip | null | undefined): string | null {
  if (!clip || isNoteClip(clip)) return null;
  const asset = assetOf(project, clip.audio.asset);
  return asset && `${asset.id} ${asset.source.content.sha256}`;
}

/** オーディオクリップの説明 (`8 拍 · break.wav · 1.5 s · 48 kHz · ステレオ`)。 */
export function clipSoundText(project: Project, clip: SoundClip): string {
  const asset = assetOf(project, clip.audio.asset);
  const sound = asset ? [asset.source.name, formatText(asset.source)] : [];
  return [`${clip.length_beats} 拍`, ...sound].join(" · ");
}
