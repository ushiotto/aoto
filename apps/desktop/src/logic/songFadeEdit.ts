// 曲の配置のフェードを、下の欄に打つことと、キーで動かすこと。DOM に依存しない。
import type { ClipId, PlacementSummary, Track } from "../types";
import type { Explained, Intent } from "./action";
import { isNoteClip } from "./clips";
import { faded, sameFades, setFade, spotOf, turnOf, type FadeSide } from "./songFade";
import { sourceIn } from "./songKeyPlace";
import { lineBeside, type Scale } from "./songRuler";

/** キーでの直し方: どちらの、フェードの切れ目を、前・次の線へ。 */
export type FadeEdit = "fade_in_back" | "fade_in_next" | "fade_out_back" | "fade_out_next";

/** 欄に打った拍にする。0 以上の数として読めなければ null (入りきらない長さは、アプリが断る)。 */
export function typeFade(track: Pick<Track, "id">, own: PlacementSummary, side: FadeSide, typed: string) {
  const beats = typed.trim() === "" ? NaN : Number(typed);
  return Number.isFinite(beats) && beats >= 0 ? setFade(track.id, own.clip.id, side, beats) : null;
}

/** 選んだ配置のフェードの切れ目を、前・次の線へ。端にいれば、することがない。 */
export const stepFade =
  (clip: ClipId, edit: FadeEdit, scale: Scale): Intent =>
  (project) => {
    const found = sourceIn(project, { clip });
    if (found === null || isNoteClip(found.own.clip)) return null;
    const { track, own } = found;
    const side = edit.startsWith("fade_in") ? "in" : "out";
    const from = { beats: turnOf(own, side), rolling: false };
    const line = lineBeside(from, edit.endsWith("next") ? 1 : -1, scale, Infinity);
    const to = line === null ? null : faded(own, side, line);
    return to === null || sameFades(to, spotOf(own)) ? null : setFade(track.id, clip, side, to[side]);
  };

/** ノートの配置で押したときの、わけ。 */
export const NOTES_DO_NOT_FADE: Explained = {
  explained: () => null,
  refusal: () => "フェードを付けられるのは、音の配置だけです",
};
