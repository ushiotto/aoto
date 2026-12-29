// ラックの依頼が当てにしていること (src/logic/premise.ts)。
import type { Project } from "../types";
import type { SentCommand } from "./action";
import { holdsMacro, isMacro, type MacroCommand } from "./premiseMacros";
import { hostIn, type Between } from "./premiseParts";
import { homeOf, membersOf, racksOf } from "./racks";

type Racked = Extract<SentCommand, { type: `rack_${string}` }>;
export type RackCommand = Racked | MacroCommand;
export const isRack = (command: SentCommand): command is RackCommand =>
  isMacro(command) || command.type.startsWith("rack_");

/** 指しているチェーン (指していなければ、ラック) と、その中のデバイス。もう無ければ undefined。 */
function aimedAt(project: Project, command: Exclude<Racked, { type: "rack_group" }>) {
  const host = hostIn(project, command.track);
  const rack = host && racksOf(host).find(({ id }) => id === command.rack.id);
  if (rack === undefined || !("chain" in command)) return rack && { devices: membersOf(rack) };
  return rack.chains.find(({ id }) => id === command.chain.id);
}

/** `target` が、ID で `id` を指しているか。画面は、番号では指さない。 */
const points = (target: number | { id: number }, id: number): boolean => typeof target !== "number" && target.id === id;

/** デバイスを置く先に、ラックのチェーンを指していれば、それがまだある。 */
export function laneThere(command: SentCommand, now: Project): boolean {
  if (command.type !== "device_move" && command.type !== "device_insert") return true;
  const { chain: into, track } = command;
  if (into === undefined || into === "none") return true;
  const host = hostIn(now, track);
  const rack = host && racksOf(host).find(({ id }) => points(into.rack, id));
  return rack?.chains.some(({ id }) => points(into.chain, id)) === true;
}

/** 指しているものが、まだある。消すなら、一緒に消えるデバイスも、確かめたものと同じ。くくるなら、デバイスがまだラックの外にある。 */
export function holdsRack(command: RackCommand, { seen, now }: Between): boolean {
  if (isMacro(command)) return holdsMacro(command, now);
  if (command.type === "rack_group") {
    const host = hostIn(now, command.track);
    return [command.first, command.last].every(
      ({ id }) => host?.devices.some((device) => device.id === id) === true && homeOf(host, id) === null,
    );
  }
  const there = aimedAt(now, command);
  if (there === undefined) return false;
  if (command.type !== "rack_remove" && command.type !== "rack_chain_remove") return true;
  return aimedAt(seen, command)?.devices.join() === there.devices.join();
}
