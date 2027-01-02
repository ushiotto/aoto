// 見つけた音の行き先のうち、ドラムのパッド。どれも依頼 1 つ (`asset_import` の `pad` か `new_pad`)。DOM に依存しない。
import type { PadId, Project, Track, TrackId } from "../types";
import { PAD_LIMITS } from "../parameters";
import type { FoundTarget } from "./foundImport";
import { findPad, isDrums, knownPads, padsOf } from "./pads";
import { padLabel } from "./padGrid";
import { plain } from "./plainText";
import { noteName } from "./rollMath";

/** マス目の 1 つ: ノートと、そこに見えているパッド (空なら null)。 */
export interface PadPlace {
  track: TrackId;
  note: number;
  pad: PadId | null;
}

export const PAD_ATTRIBUTE = "data-pad";
export const padAttribute = ({ track, note, pad }: PadPlace): { [PAD_ATTRIBUTE]: string } => ({
  [PAD_ATTRIBUTE]: [track, note, ...(pad === null ? [] : [pad])].join("/"),
});
/** 属性に書いたマスの名前を読む。マスの名前でなければ null。 */
export function parsePad(name: string | null | undefined): PadPlace | null {
  const [, track, note, pad] = /^(\d+)\/(\d+)(?:\/(\d+))?$/u.exec(name ?? "") ?? [];
  if (track === undefined || note === undefined) return null;
  return { track: Number(track), note: Number(note), pad: pad === undefined ? null : Number(pad) };
}

/** 選んでいるトラックがドラムなら、それ。音を探す欄は、そのパッドのマス目を出す。 */
export function drumsOf(project: Project, chosen: { track: TrackId } | null): Track | null {
  const track = project.tracks.find(({ id }) => id === chosen?.track);
  return track !== undefined && isDrums(track) ? track : null;
}

/** パッドの分からないトラックのマスか。 */
const isUnread = (project: Project, { track: id }: PadPlace): boolean => {
  const track = drumsOf(project, { track: id });
  return track !== null && padsOf(track) === null;
};
/** そのマスが、見せたときのままか: 見えていたパッドが同じノートにあるか、空だったマスがいまも空。分からないあいだは、変わったとは言わない。 */
export function isPlaceThere(project: Project, place: PadPlace): boolean {
  const { track: id, note, pad } = place;
  const track = drumsOf(project, { track: id });
  if (track === null) return false;
  if (isUnread(project, place)) return true;
  if (pad === null) return knownPads(track).every((one) => one.note !== note);
  const found = findPad(project, pad);
  return found?.track.id === id && found.pad.note === note;
}

/** そのマスに入れる行き先: パッドの音を替えるか、新しいパッドを足す。もう無いか、足せないか、まだ分からないなら null。 */
export function padTarget(project: Project, place: PadPlace): FoundTarget | null {
  const track = drumsOf(project, place);
  if (track === null || isUnread(project, place) || !isPlaceThere(project, place)) return null;
  const at = { id: track.id };
  const found = place.pad === null ? null : findPad(project, place.pad);
  if (found !== null) {
    const label = `${plain(track.name)} › ${padLabel(project, found.pad)}`;
    const into = { type: "pad" as const, track: at, pad: { id: found.pad.id } };
    return { what: "pad", label, title: `この音を取り込み、${label} の音にする`, into };
  }
  if (knownPads(track).length >= PAD_LIMITS.pads) return null;
  const label = `${plain(track.name)} › ${noteName(place.note)} の新しいパッド`;
  const into = { type: "new_pad" as const, track: at, note: place.note };
  return { what: "pad", label, title: `この音を取り込み、${label} の音にする`, into };
}

export const PADS_UNREAD = "ここのパッドを、まだ読んでいます";
const PADS_FULL = `ここには足せません: パッドは 1 つのトラックに ${String(PAD_LIMITS.pads)} 枚までです`;
/** {@link padTarget} が null だったわけ。 */
export const whyNoPad = (project: Project, place: PadPlace): string =>
  isUnread(project, place) ? PADS_UNREAD : PADS_FULL;

/** マス目に重ねて見せること: 運んでいる音が、どのマスの上にいて、入れられるか。 */
export interface PadLanding {
  place: PadPlace;
  /** いくつもの音なら、入るノート。 */
  notes?: readonly number[];
  isRefused: boolean;
}
export const landingOn = (landing: PadLanding | null, track: TrackId, note: number): "landing" | "refused" | null => {
  if (landing?.place.track !== track) return null;
  if (!(landing.notes ?? [landing.place.note]).includes(note)) return null;
  return landing.isRefused ? "refused" : "landing";
};
