// クリップの絵の時間。曲に置いたクリップは、置いたところのテンポと拍子で、スロットのクリップは、曲の頭のもので描く。
import type { Project } from "../types";
import type { ClipTime, LapTime } from "./clipPass";
import { clipIn, placementIn, signatureOf, type SoundClip } from "./clips";
import { songLaps, type Placed } from "./songLaps";
import { bpmAt, tempoOf, timeFrom } from "./songTempo";
import { tempoAtStart } from "./timed";
import { beatLines, type BeatLine } from "./warp";
import type { WaveWindow } from "./waveWindow";

/** 曲に置いた、長さ `length` 拍のクリップの時間。 */
export function placedTime(project: Project, placed: Placed, length: number): ClipTime {
  const song = tempoOf(project);
  const [first, ...later] = songLaps(song, placed, length);
  const tempo = bpmAt(song, first);
  const laps = [first, ...later].map((head): LapTime => timeFrom(song, head));
  // 変わらない曲は、いつも同じ 1 つのテンポで描く。
  return song.length === 1 ? { length, tempo } : { length, tempo, laps };
}

export function slotClipTime(
  project: Project,
  { id, length_beats: length }: Pick<SoundClip, "id" | "length_beats">,
): ClipTime {
  const track = clipIn(project, id)?.track;
  const placed = track && placementIn(track, id);
  return placed ? placedTime(project, placed, length) : { length, tempo: tempoAtStart(project) };
}

/** 波形に重ねる、拍と小節の線。 */
export const slotClipBeats = (project: Project, { id, audio }: SoundClip, seen: WaveWindow): BeatLine[] =>
  beatLines(audio, signatureOf(project, id), seen);
