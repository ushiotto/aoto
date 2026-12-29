// ラックのマクロ (1 つのつまみで、中のパラメータをいくつも回す) の見せ方と、直す操作。DOM に依存しない。
import { RACK_LIMITS } from "../parameters";
import type { DeviceId, DroppedMacroTarget, Macro, MacroId, MacroTarget, ParamId, Rack } from "../types";
import type { IntentCommand, ScreenCommand } from "./action";
import { descriptor, gaugeOf } from "./chain";
import { KIND_NAMES } from "./devices";
import { pointAt, type ChainHost } from "./host";
import { unitText } from "./paramValue";

type On = Pick<ChainHost, "id">;
const at = (host: On, macro: Macro) => ({ track: pointAt(host.id), macro: { id: macro.id } });

export const macrosOf = (rack: Rack): readonly Macro[] => rack.macros ?? [];

/** マクロをもう足せないわけ。足せるなら null。 */
export const addMacroRefusal = (rack: Rack): string | null =>
  macrosOf(rack).length < RACK_LIMITS.macros ? null : `1 つのラックのマクロは ${RACK_LIMITS.macros} 個までです`;

export const addMacro = (host: On, rack: Rack): ScreenCommand => ({
  type: "macro_add",
  track: pointAt(host.id),
  rack: { id: rack.id },
  name: null,
});

/** `after` にだけある、足したマクロ。 */
export const macroAdded = (before: Rack, after?: Rack): MacroId | null =>
  (after && macrosOf(after).find(({ id }) => macrosOf(before).every((macro) => macro.id !== id)))?.id ?? null;

export const removeMacro = (host: On, macro: Macro): ScreenCommand => ({ type: "macro_remove", ...at(host, macro) });

/** 名前を変える。前後の空白は落とす。空にすると、名前なし。いまと同じなら null。 */
export function renameMacro(host: On, macro: Macro, typed: string): ScreenCommand | null {
  const name = typed.trim();
  return name === macro.name ? null : { type: "macro_rename", ...at(host, macro), name };
}

export const unmapMacro = (host: On, macro: Macro, { device, param }: MacroTarget): ScreenCommand => ({
  type: "macro_unmap",
  ...at(host, macro),
  device: { id: device },
  param,
});

/** 回す。どの先も、それぞれの範囲のその位置になる。 */
export const setMacro = (host: On, macro: Macro, value: number): IntentCommand => ({
  type: "macro_set",
  ...at(host, macro),
  value,
});

/** マクロ 1 つの見せ方。 */
export interface MacroView {
  macro: Macro;
  /** つまみに出す名前。名前がなければ、番号 (`M2`)。 */
  caption: string;
  /** 読み上げの名前。 */
  label: string;
}

export const captionOf = ({ name }: Pick<Macro, "name">, index: number): string =>
  name === "" ? `M${index + 1}` : name;

/** `number` 番めのラックの、マクロの並び。 */
export const macroViews = (host: ChainHost, number: number, rack: Rack): MacroView[] =>
  macrosOf(rack).map((macro, index) => ({
    macro,
    caption: captionOf(macro, index),
    label: `${host.name} ラック ${number} マクロ ${index + 1}${macro.name === "" ? "" : ` ${macro.name}`}`,
  }));

export const targetKey = ({ device, param }: Pick<MacroTarget, "device" | "param">): string => `${device}:${param}`;

/** 先 1 つの行。 */
export interface TargetRow {
  key: string;
  target: MacroTarget;
  /** デバイスの番号と種類と、パラメータ (`3 Drive Drive`)。 */
  name: string;
  unit: string;
}

const wordsOf = (param: ParamId) => {
  const { device, label } = descriptor(param);
  return { kind: KIND_NAMES[device], label };
};

/** デバイスの、チェーンの中の番号と種類。 */
function deviceText({ devices }: ChainHost, id: DeviceId, param: ParamId): string {
  const index = devices.findIndex((device) => device.id === id);
  const { kind } = wordsOf(param);
  return index === -1 ? kind : `${index + 1} ${kind}`;
}

export const targetRows = (host: ChainHost, { targets }: Macro): TargetRow[] =>
  targets.map((target) => ({
    key: targetKey(target),
    target,
    name: `${deviceText(host, target.device, target.param)} ${wordsOf(target.param).label}`,
    unit: unitText(gaugeOf(target.param).unit),
  }));

/**
 * いちばん新しい編集で、このラックのマクロが失った先のことわり。なければ空。デバイスは、もう無いか、ラックの外にいるので、種類で呼ぶ。
 * 次の編集で、答えの一覧ごと空になる。
 */
export function lossText(dropped: readonly DroppedMacroTarget[], rack: Rack): string {
  const lost = macrosOf(rack).flatMap((macro, index) => {
    const names = dropped.flatMap(({ macro: id, param }) => {
      const { kind, label } = wordsOf(param);
      return id === macro.id ? [`${kind} ${label}`] : [];
    });
    return names.length === 0 ? [] : [`${captionOf(macro, index)}: ${names.join("、")}`];
  });
  return lost.length === 0 ? "" : `${lost.join("。")} が外れた。⌘Z で戻る`;
}
