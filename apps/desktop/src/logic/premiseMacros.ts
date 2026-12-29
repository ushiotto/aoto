// ラックのマクロの依頼が当てにしていること (src/logic/premiseRacks.ts の一部)。
import type { Project } from "../types";
import type { SentCommand } from "./action";
import { macrosOf } from "./macros";
import { hostIn } from "./premiseParts";
import { membersOf, racksOf } from "./racks";

export type MacroCommand = Extract<SentCommand, { type: `macro_${string}` }>;
export const isMacro = (command: SentCommand): command is MacroCommand => command.type.startsWith("macro_");

/** 指しているラックかマクロが、まだある。先を足すならデバイスが同じラックの中に、外すなら先が、まだある。 */
export function holdsMacro(command: MacroCommand, now: Project): boolean {
  const host = hostIn(now, command.track);
  const racks = host === undefined ? [] : racksOf(host);
  if (command.type === "macro_add") return racks.some(({ id }) => id === command.rack.id);
  const rack = racks.find((one) => macrosOf(one).some(({ id }) => id === command.macro.id));
  if (rack === undefined) return false;
  if (command.type === "macro_map") return membersOf(rack).includes(command.device.id);
  if (command.type !== "macro_unmap") return true;
  const macro = macrosOf(rack).find(({ id }) => id === command.macro.id);
  return macro?.targets.some(({ device, param }) => device === command.device.id && param === command.param) === true;
}
