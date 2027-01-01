// ラックの Command を、本物と同じく中身に当てるアプリ役 (src/test/chainHarness.ts の一部)。
import type { Command, Device, Rack, RackChain } from "../types";
import { applyMacro, isMacroCommand, type MacroCommand } from "./macroRole";
import { chainOfRack, rackOf } from "./rackFixtures";

type Racked = Extract<Command, { type: `rack_${string}` }>;
export type RackCommand = Racked | MacroCommand;
export const isRackCommand = (command: Command): command is RackCommand =>
  isMacroCommand(command) || command.type.startsWith("rack_");

interface Chained {
  devices: Device[];
  racks?: Rack[];
}
const idOf = (target: number | { id: number }): number => (typeof target === "number" ? target : target.id);

/** 足すラックの ID と、足すチェーンの ID。 */
export const NEW_RACK = 80;
export const NEW_CHAIN = 90;

function mixed(chain: RackChain, command: Racked): RackChain {
  if (command.type === "rack_chain_rename") return { ...chain, name: command.name };
  if (command.type === "rack_chain_set_gain") return { ...chain, gain_db: command.gain_db };
  return command.type === "rack_chain_set_mute" ? { ...chain, muted: command.muted } : chain;
}

/** 動かした・足したデバイス `device` を、ラックの表に入れる: 名指ししたチェーンの、いまの並び `devices` のとおりの場所へ。 */
export function placedIn(
  racks: readonly Rack[],
  devices: readonly Device[],
  device: number,
  into: Extract<Command, { type: "device_move" }>["chain"],
): Rack[] {
  if (into === undefined) return [...racks];
  const aimed = into === "none" ? null : idOf(into.chain);
  const order = devices.map(({ id }) => id);
  return racks.map((rack) => ({
    ...rack,
    chains: rack.chains.map((chain) => {
      const without = chain.devices.filter((id) => id !== device);
      const own = chain.id === aimed ? [...without, device] : without;
      return { ...chain, devices: own.toSorted((a, b) => order.indexOf(a) - order.indexOf(b)) };
    }),
  }));
}

/** ラック `rack` を、いちばん前のデバイスが `position` に来るところへ、中の並びのまま動かす。 */
function movedTo(devices: readonly Device[], racks: readonly Rack[], rack: Rack, position: number) {
  const inside = new Set(rack.chains.flatMap((chain) => chain.devices));
  const others = devices.filter(({ id }) => !inside.has(id));
  const after = others.toSpliced(position - 1, 0, ...devices.filter(({ id }) => inside.has(id)));
  const at = (one: Rack) => after.findIndex(({ id }) => one.chains.some((chain) => chain.devices.includes(id)));
  return { devices: after, racks: racks.toSorted((a, b) => at(a) - at(b)) };
}

const aimedChain = (rack: Rack, id: number | null) => rack.chains.findIndex((own) => own.id === id);

/** 複製したデバイスの ID は、もとの ID にこれを足したもの。 */
export const COPIED = 1000;

/** ラックの `at` 番めのチェーンの写しを、すぐうしろに置く。マクロは、写しも回す。 */
function twinOf(devices: readonly Device[], rack: Rack, at: number): { devices: Device[]; rack: Rack } {
  const original = rack.chains[at];
  if (original === undefined) return { devices: [...devices], rack };
  const holds = (id: number) => original.devices.includes(id);
  const last = devices.findLastIndex(({ id }) => holds(id));
  const moved = (id: number) => (holds(id) ? id + COPIED : id);
  const copies = devices.filter(({ id }) => holds(id)).map((own) => Object.assign({}, own, { id: moved(own.id) }));
  const copy: RackChain = {
    ...original,
    id: NEW_CHAIN + rack.chains.length,
    muted: true,
    devices: original.devices.map((id) => id + COPIED),
  };
  const macros = rack.macros?.map((own) => {
    const twins = own.targets.filter(({ device }) => holds(device));
    const copied = twins.map((to) => Object.assign({}, to, { device: moved(to.device) }));
    return { ...own, targets: [...own.targets, ...copied] };
  });
  return {
    devices: devices.toSpliced(last + 1, 0, ...copies),
    rack: { ...rack, chains: rack.chains.toSpliced(at + 1, 0, copy), ...(macros && { macros }) },
  };
}

export function applyRack<T extends Chained>(own: T, command: RackCommand): T {
  if (isMacroCommand(command)) return applyMacro(own, command);
  const { devices, racks = [] } = own;
  if (command.type === "rack_group") {
    const added = rackOf(NEW_RACK, chainOfRack(NEW_CHAIN, [idOf(command.first)]));
    const at = (rack: Rack) => devices.findIndex(({ id }) => rack.chains.some((chain) => chain.devices.includes(id)));
    return { ...own, racks: [...racks, added].toSorted((a, b) => at(a) - at(b)) };
  }
  const aimed = idOf(command.rack);
  const rack = racks.find(({ id }) => id === aimed);
  if (rack === undefined) return own;
  const chain = "chain" in command ? idOf(command.chain) : null;
  const gone = command.type === "rack_remove" ? rack.chains : rack.chains.filter(({ id }) => id === chain);
  const without = devices.filter(({ id }) => gone.every((one) => !one.devices.includes(id)));
  const becomes = (chains: RackChain[]) => racks.map((one) => (one.id === aimed ? { ...one, chains } : one));
  switch (command.type) {
    case "rack_ungroup":
      return { ...own, racks: racks.filter(({ id }) => id !== aimed) };
    case "rack_remove":
      return { ...own, devices: without, racks: racks.filter(({ id }) => id !== aimed) };
    case "rack_move":
      return { ...own, ...movedTo(devices, racks, rack, command.position) };
    case "rack_set_bypass":
      return {
        ...own,
        racks: racks.map((one) => (one.id === aimed ? { ...one, bypassed: command.bypassed } : one)),
      };
    case "rack_chain_remove":
      return { ...own, devices: without, racks: becomes(rack.chains.filter(({ id }) => id !== chain)) };
    case "rack_chain_add":
      return {
        ...own,
        racks: becomes([...rack.chains, chainOfRack(NEW_CHAIN + rack.chains.length, [], { muted: true })]),
      };
    case "rack_chain_duplicate": {
      const copied = twinOf(devices, rack, aimedChain(rack, chain));
      return { ...own, devices: copied.devices, racks: racks.map((one) => (one.id === aimed ? copied.rack : one)) };
    }
    case "rack_chain_rename":
    case "rack_chain_set_gain":
    case "rack_chain_set_mute":
      return { ...own, racks: becomes(rack.chains.map((one) => (one.id === chain ? mixed(one, command) : one))) };
    default:
      return command satisfies never;
  }
}
