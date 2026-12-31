import type { ReactNode } from "react";
import { useLoopHits } from "../hooks/useLoopHits";
import type { Turning } from "../hooks/useTurn";
import type { WaveHand } from "../hooks/useWaveWindow";
import type { SoundClip } from "../logic/clips";
import { clipDrawing, clipHandles, clipHandleText, clipNotes } from "../logic/clipWave";
import { beatLines } from "../logic/warp";
import type { Asset, SampleOutline, View, WarpMarker } from "../types";
import { WavePlot } from "./WavePlot";
import { WaveSight } from "./WaveSight";

interface Props {
  view: View;
  clip: SoundClip;
  asset: Asset;
  turning: Turning;
  /** 読み上げの名前の頭 (どのトラックの、どのクリップか)。 */
  prefix: string;
  /** 波形のすぐ上に、同じ幅で並べるもの。 */
  above?: ReactNode;
  /** 波形の絵に重ねて描くもの。 */
  over?: ReactNode;
  /** 波形の下に添える知らせ。 */
  notes: readonly string[];
  /** 見ている範囲と、その動かし方。 */
  sight: WaveHand;
  /** 音の全体の絵と、見ている範囲の細かい絵。 */
  outline: SampleOutline | null;
  part: SampleOutline | null;
  /** 帯のマーカー。見えていないものを数える。 */
  markers?: readonly WarpMarker[] | undefined;
}

const NO_MARKERS: readonly WarpMarker[] = [];

/** オーディオクリップの音の波形と、区間・始まり・ループ・フェードのハンドル。 */
export function ClipWave({
  view,
  clip,
  asset,
  turning,
  prefix,
  above,
  over,
  notes,
  sight,
  outline,
  part,
  markers = NO_MARKERS,
}: Props) {
  const { audio } = clip;
  const { source } = asset;
  const time = { length: clip.length_beats, tempo: view.project.tempo };
  const hits = useLoopHits(view, asset, clip, outline);
  const handles = clipHandles(audio, source, time.tempo, hits);
  return (
    <WavePlot
      outline={outline}
      part={part}
      seen={sight.seen}
      sight={sight}
      below={<WaveSight seen={sight.seen} source={source} handles={handles} markers={markers} reveal={sight.reveal} />}
      {...clipDrawing(audio, source, time, hits)}
      handles={handles}
      textOf={(handle) => clipHandleText(handle, source)}
      beats={beatLines(audio, view.project.transport.time_signature, sight.seen)}
      above={above}
      over={over}
      notes={[...clipNotes(audio, source, time, hits), ...notes]}
      turning={turning}
      prefix={prefix}
    />
  );
}
