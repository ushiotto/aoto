// クリップの絵の時間。テンポは、曲の頭のもの。小節は、曲に置いたクリップなら、置いたところの拍子で引く。
import type { Clip, Project } from "../types";
import type { ClipTime } from "./clipWave";
import { signatureOf, type SoundClip } from "./clips";
import { tempoAtStart } from "./timed";
import { beatLines, type BeatLine } from "./warp";
import type { WaveWindow } from "./waveWindow";

export const slotClipTime = (project: Project, { length_beats: length }: Pick<Clip, "length_beats">): ClipTime => ({
  length,
  tempo: tempoAtStart(project),
});

/** 波形に重ねる、拍と小節の線。 */
export const slotClipBeats = (project: Project, { id, audio }: SoundClip, seen: WaveWindow): BeatLine[] =>
  beatLines(audio, signatureOf(project, id), seen);
