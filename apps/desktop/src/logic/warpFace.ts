// ワープの帯に出す文字。DOM に依存しない。
import type { Asset, Project } from "../types";
import type { SoundClip } from "./clips";
import { formatSignature } from "./transport";
import { ownBars, ownTempo } from "./warp";
import { signatureAtStart } from "./timed";

const shown = (value: number | null) => (value === null ? null : String(Number(value.toFixed(3))));

/** 入れてあるか、もとのテンポと、鳴らす区間の小節の数 (決めていなければ null)。 */
export function warpFace(project: Pick<Project, "transport">, { id, audio }: SoundClip, { source }: Asset) {
  const [tempo, bars] = [
    shown(ownTempo(audio.warp?.markers ?? [], source)),
    shown(ownBars(audio, signatureAtStart(project))),
  ];
  const { start, end } = audio.region;
  /** どのクリップの、どの音か。 */
  const sound = `${id} ${audio.asset} ${source.content.sha256}`;
  return {
    on: audio.warp?.enabled === true,
    tempo,
    bars,
    /** 欄の文字が、何のことか。「1 小節」は、区間と拍子が替われば、別の長さになる。 */
    about: {
      tempo: `${sound} ${tempo}`,
      bars: `${sound} ${bars} ${start}-${end} ${formatSignature(signatureAtStart(project))}`,
    },
  };
}
