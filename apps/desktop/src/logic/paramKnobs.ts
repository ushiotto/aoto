// デバイスとドラムのパッドのパラメータを、つまみの値として読み書きする (src/logic/knobs.ts の一部)。
import type { Device, Pad, ParamId, Project, Track } from "../types";
import { isDeviceParam } from "./chain";
import { findDevice, setParam, valueOf } from "./devices";
import type { Knobs } from "./knobs";
import { padKey, padOwner, type Owner } from "./owner";
import { findPad, knownPads, padMayBeThere, setPadParam } from "./pads";

const knobsOf = (home: Device | Pad, set: (param: ParamId, value: number) => ReturnType<Knobs["set"]>): Knobs => ({
  read: (param) => {
    const value = isDeviceParam(param) ? valueOf(home, param) : undefined;
    return typeof value === "number" ? value : undefined;
  },
  set: (param, value) => {
    if (!isDeviceParam(param)) throw new Error(`${param} は、デバイスの値ではありません`);
    return set(param, value);
  },
});

/** デバイスかパッドのつまみ。もう無いか、ほかの持ち主なら null。 */
export function paramKnobs(project: Project, owner: Owner): Knobs | null {
  const id = padOwner(owner);
  const own = id === null ? null : findPad(project, id);
  if (own !== null) return knobsOf(own.pad, (param, value) => setPadParam(own.track, own.pad, param, value));
  const found = typeof owner === "string" ? null : findDevice(project, owner);
  return found && knobsOf(found.device, (param, value) => setParam(found.host, found.device, param, value));
}

/** パッドが、まだあるか。分からない並びがあるあいだは、無いとは言わない。パッドでなければ null。 */
export function isPadThere(project: Project, owner: Owner): boolean | null {
  const id = padOwner(owner);
  return id === null ? null : padMayBeThere(project, id);
}

/** 動かしている値を `over` で重ねた、パッドの並び。どれも動かしていなければ null。 */
export function withPads(
  track: Track,
  touched: (owner: Owner) => boolean,
  over: (owner: Owner, pad: Pad) => Pad,
): Track["pads"] | null {
  const list = knownPads(track);
  if (track.pads === undefined || !list.some(({ id }) => touched(padKey(id)))) return null;
  return { ...track.pads, list: list.map((pad) => over(padKey(pad.id), pad)) };
}
