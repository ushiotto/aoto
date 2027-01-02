// つまみの動きを書く依頼 (src/logic/touch.ts) のテストの土台: 本物の入口と送る列に、答えを 1 つずつ返す。
import { createEditor } from "../logic/editor";
import type { Hand } from "../logic/hand";
import { createOutbox } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import type { Device, Request, View, Writing } from "../types";
import { tick } from "./closeHarness";
import { playhead } from "./fixtures";
import { at as shownAt, drive } from "./handStage";
import { pressIn } from "./steps";

export const ARMED: Writing = { armed: true, hands: [], refused: [] };
export const armed = (revision: number, writing: Writing = ARMED, devices: readonly Device[] = drive(0)): View =>
  shownAt(revision, devices, { playhead: playhead({ rolling: true, writing }) });

/** 送った依頼のうち、手の動き。 */
export const touches = (sent: readonly Request[]) =>
  sent.flatMap((request) => (request.op === "touch" ? [request] : []));

const show = () => {};

/** 答えを 1 つずつ返す、編集の入口。時計は `clock.ms`。 */
export function desk(first: View) {
  const clock = { ms: 1000 };
  const sent: Request[] = [];
  const answers: ((outcome: Outcome) => void)[] = [];
  const now: { hand: Hand | null } = { hand: null };
  const timers = new Set<{ due: number; run: () => void }>();
  const after = (ms: number, run: () => void) => {
    const timer = { due: clock.ms + ms, run };
    timers.add(timer);
    return () => {
      timers.delete(timer);
    };
  };
  const outbox = createOutbox({
    withClip: (view) => Promise.resolve(view),
    withLine: (view) => Promise.resolve(view),
    withLists: (view) => Promise.resolve(view),
    execute: (request) => {
      sent.push(request);
      return new Promise((resolve) => {
        answers.push(resolve);
      });
    },
    after: () => () => {},
    waiting: () => {},
  });
  const editor = createEditor({
    outbox,
    after,
    now: () => clock.ms,
    changed: (hand) => {
      now.hand = hand;
    },
  });
  editor.heard(first);
  return {
    clock,
    sent,
    editor,
    /** 待っている約束の数。 */
    waits: () => timers.size,
    /** 時計を `ms` 進め、来た約束を果たす。 */
    pass: async (ms: number) => {
      clock.ms += ms;
      for (const timer of timers) {
        if (timer.due > clock.ms) continue;
        timers.delete(timer);
        timer.run();
      }
      await tick();
    },
    dragging: () => now.hand?.drag !== null,
    press: (grip: string, target: Parameters<typeof pressIn>[2]) => {
      editor.turn(first, pressIn(first.project, grip, target, [0, 0]), show);
    },
    move: (grip: string, ...pointer: number[]) => {
      clock.ms += 10;
      editor.turn(first, { kind: "move", grip, pointer, fine: false }, show);
    },
    end: (grip: string, kind: "release" | "gone" | "cancel" = "release") => {
      clock.ms += 10;
      editor.turn(first, { kind, grip }, show);
    },
    answer: async (outcome: View | Outcome) => {
      answers.shift()?.("ok" in outcome ? outcome : { ok: true, view: outcome });
      await tick();
    },
    run: (action: Parameters<typeof editor.run>[1]) => {
      editor.run(first, action, show);
    },
  };
}
