// テスト用: `project` を見て、つまみを 1 刻み動かす・既定値に戻す・掴む操作。
import type { KnobParam } from "../logic/chain";
import type { TurnEvent } from "../logic/hand";
import { holding } from "../logic/held";
import { resetKnobs, stepKnob, type KnobAction } from "../logic/knobAction";
import { findKnobs } from "../logic/knobs";
import { parseOwner, sendKey, type Owner } from "../logic/owner";
import type { Project } from "../types";
import { commandOf } from "./onlyCommand";

export interface Target {
  owner: Owner;
  params: readonly KnobParam[];
}

const EQ = 1006;
export const SATURATOR = 1007;
/** 掴めるもの: EQ のハンドル (2 つの値)、同じ値のつまみ、別の値のつまみ、別のデバイスのつまみ、センド。 */
export const TARGETS: readonly Target[] = [
  { owner: EQ, params: ["eq_bell1_hz", "eq_bell1_db"] },
  { owner: EQ, params: ["eq_bell1_db"] },
  { owner: EQ, params: ["eq_bell1_q"] },
  { owner: SATURATOR, params: ["sat_drive_db"] },
  { owner: SATURATOR, params: ["sat_output_db"] },
  { owner: sendKey(10, 20), params: ["level_db"] },
];

export const stepIn = (seen: Project, owner: Owner, param: KnobParam, direction: 1 | -1, fine = false): KnobAction =>
  stepKnob(holding(seen, owner), param, direction, fine);
export const resetIn = (seen: Project, { owner, params }: Target): KnobAction =>
  resetKnobs(holding(seen, owner), params);
/** `seen` のままで送るときの Command。 */
export const steppedIn = (...[seen, ...rest]: Parameters<typeof stepIn>) => commandOf(stepIn(seen, ...rest), seen);

export const pressIn = (
  seen: Project,
  grip: string,
  { owner, params }: Target,
  pointer: readonly number[],
): TurnEvent => ({
  kind: "press",
  grip,
  held: holding(seen, owner),
  params,
  pointer,
});

/** 値の名前 (`<持ち主>:<パラメータ>`) の持ち主が、`project` にまだあるか。 */
export function isKnown(seen: Project, name: string): boolean {
  const owner = parseOwner(name.slice(0, name.lastIndexOf(":")));
  return owner !== null && findKnobs(seen, owner) !== null;
}
