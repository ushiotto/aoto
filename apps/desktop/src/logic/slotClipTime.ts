// スロットのクリップの絵の時間。曲に置かれていないので、曲の頭のテンポと拍子で描く。
import type { AudioClip, Clip, Project } from "../types";
import type { ClipTime } from "./clipWave";
import { signatureAtStart, tempoAtStart } from "./timed";
import { beatLines, type BeatLine } from "./warp";
import type { WaveWindow } from "./waveWindow";

export const slotClipTime = (project: Project, { length_beats: length }: Pick<Clip, "length_beats">): ClipTime => ({
  length,
  tempo: tempoAtStart(project),
});

/** 波形に重ねる、拍と小節の線。 */
export const slotClipBeats = (project: Project, audio: AudioClip, seen: WaveWindow): BeatLine[] =>
  beatLines(audio, signatureAtStart(project), seen);
