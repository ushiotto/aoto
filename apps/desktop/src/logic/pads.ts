// ドラムのパッド: どれを指しているか、鳴らす音、値を決める Command。DOM に依存しない。
import { PAD_LIMITS } from "../parameters";
import type { Asset, Device, Pad, PadId, ParamId, ParamValue, Project, Track, View } from "../types";
import type { ScreenCommand } from "./action";
import { padKey } from "./owner";
import type { PadPlayRequest } from "./request";
import { assetOf } from "./sampler";
import { lacksPads } from "./toldLists";

/** `track` の音源がドラムか。パッドは、ほかの音源を選んでいるあいだも残っているが、鳴らない。 */
export const isDrums = ({ devices }: { devices: readonly Device[] }): boolean =>
  devices.some((device) => device.kind === "instrument" && device.instrument === "drums");

type HasPads = Pick<Track, "pads">;
/**
 * トラックのパッド。まだ分からなければ null: 「空のマス」とも「もう無い」とも言えない。1 枚も無いトラックには、並びそのものが無いので、
 * 分からないなら、少なくとも 1 枚はある。見つからなくても困らないところだけ、{@link knownPads} を使う。
 */
export const padsOf = ({ pads }: HasPads): readonly Pad[] | null => (pads === undefined ? [] : pads.list);
/** 分かっているパッドだけ。見つからなくても「無い」とは言えない。 */
export const knownPads = (track: HasPads): readonly Pad[] => padsOf(track) ?? [];

/** パッドの分かっているトラック。マス目 (src/logic/padGrid.ts) は、これからだけ作る。 */
export type Kit = Track & { pads?: { at: number; list: Pad[] } };
export const isKit = (track: Track): track is Kit => padsOf(track) !== null;

/** `project` の中の、パッド `id` と、それがあるトラック。もう無いか、分からなければ null。 */
export function findPad(project: Project, id: PadId): { track: Track; pad: Pad } | null {
  for (const track of project.tracks) {
    const pad = knownPads(track).find((own) => own.id === id);
    if (pad !== undefined) return { track, pad };
  }
  return null;
}

/** パッド `id` があるか、まだ読んでいない並びにあるかもしれない。「もう無い」と言えるのは、これが偽のときだけ。 */
export const padMayBeThere = (project: Project, id: PadId): boolean =>
  findPad(project, id) !== null || lacksPads(project);

/** パッド `id` で鳴る音の名前: どのパッドの、どの音声ファイルの、どの中身か。音がなければ null。 */
export function padSound(project: Project, id: PadId): string | null {
  const pad = findPad(project, id)?.pad;
  const asset = pad === undefined ? null : assetOf(project, pad.sample);
  return asset && `${padKey(id)} ${asset.id} ${asset.source.content.sha256}`;
}

/** パッドのパラメータ 1 つを、決まった値にする。 */
export const setPadParam = <P extends ParamId>(
  track: Pick<Track, "id">,
  pad: Pick<Pad, "id">,
  param: P,
  value: ParamValue,
) => ({
  type: "device_set_param" as const,
  track: { id: track.id },
  device: { pad: { id: pad.id } },
  param,
  value,
});

const at = (track: Track, pad: Pad) => ({ track: { id: track.id }, pad: { id: pad.id } });

/** パッドを 1 度鳴らす。 */
export const playPad = (view: Pick<View, "document">, track: Track, pad: Pad): PadPlayRequest => ({
  op: "pad_play",
  ...at(track, pad),
  velocity: PAD_LIMITS.velocity,
  expected_document: view.document,
});

/** ノート `note` に、音 `asset` (なければ、音のない) のパッドを足す。 */
export const addPad = (track: Track, note: number, asset: Asset | null): ScreenCommand => ({
  type: "pad_add",
  track: { id: track.id },
  note,
  ...(asset && { asset: { id: asset.id } }),
});
export const removePad = (track: Track, pad: Pad): ScreenCommand => ({ type: "pad_remove", ...at(track, pad) });
export const clearPads = (track: Track): ScreenCommand => ({ type: "pads_clear", track: { id: track.id } });
export const renamePad = (track: Track, pad: Pad, name: string): ScreenCommand => ({
  type: "pad_rename",
  ...at(track, pad),
  name,
});
export const setPadSample = (track: Track, pad: Pad, asset: Asset | null): ScreenCommand => ({
  type: "pad_set_sample",
  ...at(track, pad),
  asset: asset && { id: asset.id },
});
/** パッドを鳴らすノートと、強さの範囲を決める。 */
export const setPadKeys = (track: Track, pad: Pad, keys: Pick<Pad, "note" | "low" | "high">): ScreenCommand => ({
  type: "pad_set_keys",
  ...at(track, pad),
  note: keys.note,
  low: keys.low,
  high: keys.high,
});
