// マクロの Command を、本物と同じく中身に当てるアプリ役 (src/test/rackRole.ts の一部)。画面の指し方 (ID) だけを受け付ける。
import { reached } from "../logic/macroKnobs";
import { macrosOf } from "../logic/macros";
import type { Command, Device, Macro, Rack } from "../types";
import { macroOf } from "./rackFixtures";

export type MacroCommand = Extract<Command, { type: `macro_${string}` }>;
export const isMacroCommand = (command: Command): command is MacroCommand => command.type.startsWith("macro_");

/** 足すマクロの ID (ラックにいくつあるかを足す)。 */
export const NEW_MACRO = 100;

function edited(macro: Macro, command: MacroCommand): Macro {
  if (command.type === "macro_rename") return { ...macro, name: command.name };
  if (command.type === "macro_set") return { ...macro, value: command.value };
  if (command.type !== "macro_unmap") return macro;
  const { device, param } = command;
  const gone = (target: Macro["targets"][number]) =>
    target.param === param && typeof device !== "number" && target.device === device.id;
  return { ...macro, targets: macro.targets.filter((target) => !gone(target)) };
}

export function applyMacro<T extends { devices: Device[]; racks?: Rack[] }>(own: T, command: MacroCommand): T {
  const { devices, racks = [] } = own;
  if (command.type === "macro_add") {
    const aimed = typeof command.rack === "number" ? command.rack : command.rack.id;
    const added = (rack: Rack) => macroOf(NEW_MACRO + macrosOf(rack).length, [], { name: command.name ?? "" });
    return {
      ...own,
      racks: racks.map((rack) => (rack.id === aimed ? { ...rack, macros: [...macrosOf(rack), added(rack)] } : rack)),
    };
  }
  const { macro: aimed } = command;
  const isAimed = ({ id }: Macro) => "id" in aimed && aimed.id === id;
  const kept = (all: readonly Macro[]) =>
    command.type === "macro_remove"
      ? all.filter((macro) => !isAimed(macro))
      : all.map((macro) => (isAimed(macro) ? edited(macro, command) : macro));
  const turns =
    command.type === "macro_set" ? racks.flatMap((rack) => macrosOf(rack).filter((macro) => isAimed(macro))) : [];
  const values = (device: Device) =>
    turns.flatMap(({ targets }) =>
      targets.flatMap((target) =>
        target.device === device.id && command.type === "macro_set"
          ? [[target.param, reached(target, command.value)] as const]
          : [],
      ),
    );
  const moved = (device: Device): Device => ({ ...device, ...Object.fromEntries(values(device)) });
  const after = (rack: Rack): Rack => ({ ...rack, macros: kept(macrosOf(rack)) });
  return { ...own, devices: devices.map((device) => moved(device)), racks: racks.map((rack) => after(rack)) };
}
