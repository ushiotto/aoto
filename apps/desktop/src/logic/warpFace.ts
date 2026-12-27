// ワープの帯に出す文字。DOM に依存しない。
import type { Asset, Project } from "../types";
import type { SoundClip } from "./clips";
import { ownBars, ownTempo } from "./warp";

const shown = (value: number | null) => (value === null ? null : String(Number(value.toFixed(3))));

/** 入れてあるか、もとのテンポと、鳴らす区間の小節の数 (決めていなければ null)。 */
export function warpFace(project: Pick<Project, "transport">, { audio }: SoundClip, { source }: Asset) {
  return {
    on: audio.warp?.enabled === true,
    tempo: shown(ownTempo(audio.warp?.markers ?? [], source)),
    bars: shown(ownBars(audio, project.transport.time_signature)),
  };
}
