// ドラムのパッドの依頼と、音作りの値が当てにしていること (src/logic/premise.ts)。
import type { Pad, Project } from "../types";
import type { SentCommand } from "./action";
import { findPad, knownPads, padSound, padsOf } from "./pads";
import { deviceThere, sameAsset, sameInstrument, sameSound, trackIn, type Between } from "./premiseParts";
import { isPlace } from "./sampler";

export type PadCommand = Extract<SentCommand, { type: `pad_${string}` | "pads_clear" }>;
export const isPad = (command: SentCommand): command is PadCommand =>
  command.type.startsWith("pad_") || command.type === "pads_clear";

/** 値を決めるデバイスかパッドが、まだある。音の中の場所は、見ていた音の中でだけ意味がある。 */
export function holdsParam(
  { track, device, param }: Extract<SentCommand, { type: "device_set_param" }>,
  between: Between,
): boolean {
  const { seen, now } = between;
  if (!("pad" in device)) {
    return deviceThere({ track, device }, between) && (!isPlace(param) || sameSound({ track }, between));
  }
  const { id } = device.pad;
  return findPad(now, id) !== null && (!isPlace(param) || padSound(now, id) === padSound(seen, id));
}

interface Id {
  id: number;
}
const padsIn = (project: Project, track: Id) => knownPads(trackIn(project, track) ?? {});
/** そのドラムのパッドがまだあり、音源も、選んである音も、見ていたまま。 */
export function samePad({ track, pad }: { track: Id; pad: Id }, between: Between): boolean {
  const own = (project: Project) => padsIn(project, track).find(({ id }) => id === pad.id);
  const found = own(between.now);
  return found !== undefined && found.sample === own(between.seen)?.sample && sameInstrument({ track }, between);
}

/** `track` のパッドのうち `isMeant` のものが、見ていたまま。どちらかで分からなければ、そうとは言えない。 */
function samePads({ seen, now }: Between, track: Id, isMeant: (pad: Pad) => boolean): boolean {
  const idsIn = (project: Project) => {
    const own = trackIn(project, track);
    const pads = own === undefined ? null : padsOf(own);
    return pads?.flatMap((pad) => (isMeant(pad) ? [pad.id] : [])).join();
  };
  const before = idsIn(seen);
  return before !== undefined && idsIn(now) === before;
}

/** 指しているパッドと、いっしょに決めた音が、見ていたまま。 */
export function holdsPad(command: PadCommand, between: Between): boolean {
  const { seen, now } = between;
  const { track } = command;
  switch (command.type) {
    case "pad_add": {
      const { asset, note } = command;
      // 同じノートのパッドが、見ていたまま: だれかが足した・重なったところに、もう 1 枚は足さない。
      return (
        sameInstrument(command, between) &&
        samePads(between, track, (pad) => pad.note === note) &&
        (asset === undefined || sameAsset({ asset }, between))
      );
    }
    case "pad_rename":
      return padsIn(now, track).some(({ id }) => id === command.pad.id);
    case "pad_remove":
    case "pad_set_keys": {
      const own = (project: Project) => {
        const pad = padsIn(project, track).find(({ id }) => id === command.pad.id);
        return pad && [pad.note, pad.low, pad.high].join();
      };
      return samePad(command, between) && own(now) === own(seen);
    }
    case "pad_set_sample": {
      const { asset } = command;
      return samePad(command, between) && (asset === null || sameAsset({ asset }, between));
    }
    case "pad_set_chain": {
      const { chain } = command;
      const racks = trackIn(now, track)?.racks ?? [];
      const there = racks.some((rack) => rack.chains.some(({ id }) => id === chain?.id));
      return samePad(command, between) && (chain === null || there);
    }
    case "pads_clear":
      // 確かめたパッドだけ。あとから足されたものは、消さない。
      return samePads(between, track, () => true);
    default:
      return command satisfies never;
  }
}
