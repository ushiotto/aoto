// マクロの先を選ぶ・範囲を直す・ずれを見る。DOM に依存しない。
import { RACK_LIMITS } from "../parameters";
import type { DeviceId, DeviceKind, Macro, MacroId, MacroTarget, Rack } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { KIND_NAMES, paramsOf } from "./devices";
import type { Texts } from "./draft";
import { findHost, pointAt, type ChainHost } from "./host";
import { macrosOf, targetKey } from "./macros";
import { targetText } from "./mapWords";
import { parseParam } from "./paramValue";
import { membersOf, racksOf } from "./racks";

type At = Pick<MacroTarget, "device" | "param">;
const same = (one: At, other: At) => one.device === other.device && one.param === other.param;
const place = (host: Pick<ChainHost, "id">, macro: MacroId, { device, param }: At) => ({
  track: pointAt(host.id),
  macro: { id: macro },
  device: { id: device },
  param,
});

/** 先に選べるパラメータ 1 つ。 */
export interface TargetOption extends At {
  key: string;
  label: string;
  /** 部品の名前 (`data-map`)。 */
  map: string;
  /** もう、このマクロの先か。 */
  mine: boolean;
}

/** 先を、もう足せないわけ。足せるなら null。 */
export const addTargetRefusal = ({ targets }: Macro): string | null =>
  targets.length < RACK_LIMITS.targets ? null : `先は、マクロ 1 つに ${RACK_LIMITS.targets} 個まで`;

/** `macro` の先に選べるもの、デバイスごと: 同じラックの中の、線の引けるパラメータ。別のマクロが回しているものは、選べない。 */
export function targetGroups(host: ChainHost, rack: Rack, macro: Macro) {
  const members = membersOf(rack);
  const taken = macrosOf(rack).flatMap(({ id, targets }) => (id === macro.id ? [] : targets));
  const optionsOf = (device: DeviceId, kind: DeviceKind): TargetOption[] =>
    paramsOf(kind)
      .filter((one) => one.automation === "linear")
      .flatMap(({ id: param, label }) => {
        const at = { device, param };
        if (taken.some((target) => same(target, at))) return [];
        const map = targetText({ type: "device_param", track: pointAt(host.id), device: { id: device }, param });
        return [{ ...at, key: targetKey(at), label, map, mine: macro.targets.some((target) => same(target, at)) }];
      });
  return host.devices
    .filter(({ id }) => members.includes(id))
    .map(({ id, kind }) => ({
      label: `${host.devices.findIndex((own) => own.id === id) + 1} ${KIND_NAMES[kind]}`,
      options: optionsOf(id, kind),
    }))
    .filter(({ options }) => options.length > 0);
}

/** 先に足す。範囲は、パラメータの端から端まで。 */
export const mapMacro = (host: Pick<ChainHost, "id">, macro: MacroId, at: At): ScreenCommand => ({
  type: "macro_map",
  ...place(host, macro, at),
  from: null,
  to: null,
});

/** 打ち込まれた範囲。書き換えた側だけを替える。数として読めないか、変わっていなければ null。範囲の外は、アプリが理由を言って断る。 */
export function typedTargetRange(
  host: Pick<ChainHost, "id">,
  macro: MacroId,
  target: MacroTarget,
  texts: Texts<"from" | "to">,
): ScreenCommand | null {
  const read = (text: string | undefined) => (text === undefined ? null : parseParam(target.param, text));
  const [from, to] = [read(texts.from), read(texts.to)];
  const unread = (texts.from !== undefined && from === null) || (texts.to !== undefined && to === null);
  if (unread || ((from ?? target.from) === target.from && (to ?? target.to) === target.to)) return null;
  return { type: "macro_map", ...place(host, macro, target), from, to };
}

/** 向きを逆にする: 0 のときの値と、1 のときの値を入れ替える。 */
export const invertTarget =
  (host: Pick<ChainHost, "id">, macro: MacroId, at: At): Intent =>
  (project) => {
    const now = findHost(project, host.id);
    const macros = now === undefined ? [] : racksOf(now).flatMap((rack) => macrosOf(rack));
    const found = macros.find(({ id }) => id === macro)?.targets.find((target) => same(target, at));
    return found ? { type: "macro_map", ...place(host, macro, at), from: found.to, to: found.from } : null;
  };
