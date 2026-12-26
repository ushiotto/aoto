// つまみの値の状態機械 (src/logic/hand.ts) のテストの土台: 出来事を 1 つずつ渡し、送ったものと、画面に出る値を見る。
import type { KnobParam } from "../logic/chain";
import { findDevice } from "../logic/devices";
import type { Owner } from "../logic/knobs";
import { EMPTY_HAND, step, withHand, type Edit, type Hand, type HandEvent, type Send } from "../logic/hand";
import type { Delivery } from "../logic/outbox";
import { SHOW } from "../logic/request";
import type { Device, FailureKind, View } from "../types";
import { eqDevice, saturatorDevice } from "./deviceFixtures";
import { project, track, view } from "./fixtures";

export const DRIVE = { owner: 1007, params: ["sat_drive_db"] } as const;
export const OUTPUT = { owner: 1007, params: ["sat_output_db"] } as const;
export const GAIN = { owner: 1006, params: ["eq_bell1_db"] } as const;
export const HANDLE = { owner: 1006, params: ["eq_bell1_hz", "eq_bell1_db"] } as const;

/** revision `at` の表示。 */
export const at = (
  revision: number,
  devices: readonly Device[] = [eqDevice(), saturatorDevice()],
  more: Partial<View> = {},
) =>
  view({
    revision,
    sequence: String(revision),
    project: project({ tracks: [track({ devices: [...devices] })] }),
    ...more,
  });
export const drive = (db: number) => [eqDevice(), saturatorDevice({ sat_drive_db: db })];
export const passed = (shown: View): Delivery => ({
  sent: true,
  request: SHOW,
  outcome: { ok: true, view: shown },
  dropped: 0,
});
export const refused = (kind: FailureKind): Delivery => ({
  sent: true,
  request: SHOW,
  outcome: { ok: false, refusal: { kind, message: "no" } },
  dropped: 0,
});

/** 状態機械 1 つと、送ったもの。 */
export function stage() {
  const state: { hand: Hand; sent: Send[] } = { hand: EMPTY_HAND, sent: [] };
  const on = (event: HandEvent) => {
    const { hand, send } = step(state.hand, event);
    state.hand = hand;
    if (send !== null) state.sent.push(send);
  };
  on({ kind: "foreign", view: at(1) });
  const editOf = (index: number): Edit => {
    const found = state.sent[index];
    if (found === undefined) throw new Error(`nothing was sent at ${index}`);
    return found.edit;
  };
  return {
    state,
    on,
    press: (grip: string, target: { owner: Owner; params: readonly KnobParam[] }) => {
      on({ kind: "press", grip, ...target, pointer: [0, 0] });
    },
    move: (grip: string, ...pointer: readonly number[]) => {
      on({ kind: "move", grip, pointer, fine: false });
    },
    release: (grip: string) => {
      on({ kind: "release", grip });
    },
    answer: (index: number, delivery: Delivery) => {
      on({ kind: "delivered", edit: editOf(index).id, delivery });
    },
    /** 画面に出る値。 */
    shown: (device: number, param: string) => {
      const found = state.hand.seen && findDevice(withHand(state.hand, state.hand.seen.project), device);
      return new Map<string, unknown>(Object.entries(found?.device ?? {})).get(param);
    },
    values: () => state.sent.map(({ edit }) => edit.values.map(({ value }) => value)),
  };
}
