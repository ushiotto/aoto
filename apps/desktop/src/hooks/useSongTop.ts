import type { Action } from "../logic/action";
import type { Scale } from "../logic/songRuler";
import type { Project } from "../types";
import { useSongRuler, type RulerHand } from "./useSongRuler";
import { useSongSignature, type SignatureHand } from "./useSongSignature";
import { useSongTempo, type TempoHand } from "./useSongTempo";

/** 曲の目盛りの上の手: 頭出しとループの範囲と、拍子とテンポの変化。 */
export interface TopHand {
  ruler: RulerHand;
  signature: SignatureHand;
  tempo: TempoHand;
}
export const useSongTop = (project: Project, scale: Scale, run: (action: Action) => void): TopHand => ({
  ruler: useSongRuler(project.transport, scale, run),
  signature: useSongSignature(project, scale, run),
  tempo: useSongTempo(project, scale, run),
});
