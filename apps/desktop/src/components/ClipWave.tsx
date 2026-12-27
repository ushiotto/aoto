import type { ReactNode } from "react";
import { outlineOf, useOutline } from "../hooks/useOutline";
import { useOutputRate } from "../hooks/useOutputRate";
import type { Turning } from "../hooks/useTurn";
import type { SoundClip } from "../logic/clips";
import { clipDrawing, clipHandles, clipHandleText, clipNotes } from "../logic/clipWave";
import { beatLines } from "../logic/warp";
import { hitsOf } from "../logic/warpJoin";
import type { Asset, View } from "../types";
import { WavePlot } from "./WavePlot";

interface Props {
  view: View;
  clip: SoundClip;
  asset: Asset;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのクリップか)。 */
  prefix: string;
  /** 波形のすぐ上に、同じ幅で並べるもの。 */
  above?: ReactNode;
  /** 波形の下に添える知らせ。 */
  notes: readonly string[];
}

/** オーディオクリップの音の波形と、区間・始まり・ループ・フェードのハンドル。 */
export function ClipWave({ view, clip, asset, turning, prefix, above, notes }: Props) {
  const { audio } = clip;
  const { source } = asset;
  const time = { length: clip.length_beats, tempo: view.project.tempo };
  const outline = useOutline(outlineOf(view, asset));
  const hits = hitsOf(outline, useOutputRate());
  return (
    <WavePlot
      outline={outline}
      {...clipDrawing(audio, source, time, hits)}
      handles={clipHandles(audio, source, time.tempo, hits)}
      textOf={(handle) => clipHandleText(handle, source)}
      beats={beatLines(audio, source, view.project.transport.time_signature)}
      above={above}
      notes={[...clipNotes(audio, source, time, hits), ...notes]}
      turning={turning}
      prefix={prefix}
    />
  );
}
