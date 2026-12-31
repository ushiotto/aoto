// 止めるつもりのスペースキーと、ほかの誰かの操作を、決まった乱数の順に起こす (src/logic/outboxSpace.test.ts)。
import { PATIENCE_MS } from "../logic/hurry";
import type { Delivery, Pending } from "../logic/outbox";
import type { Request, View } from "../types";
import { outboxApp, refused } from "./outboxHarness";
import { dice, nameOf, playing, press, settle } from "./stopRandom";

const isIdle = ({ unanswered, queued }: Pending) => unanswered + queued === 0;

/** 曲を鳴らす・止めるアプリ役と、ほかの誰か。依頼は、答えるときに実行する: それまでに、ほかの誰かが変えている。 */
function songApp() {
  const app = outboxApp();
  let state = { document: 1, revision: 1, sequence: 1, on: true };
  const shown = (): View => ({
    ...playing(state.revision, state.on),
    document: `00000000000000a1.${state.document}`,
    sequence: String(state.sequence),
  });
  const become = (change: Partial<typeof state>) => {
    state = { ...state, ...change, sequence: state.sequence + 1 };
  };
  /** 音を出した依頼。 */
  const started = new Set<Request>();
  let answered = 0;
  const isStale = (request: Request) =>
    ("expected_document" in request && request.expected_document !== shown().document) ||
    ("expected_revision" in request && request.expected_revision !== state.revision);
  const execute = (request: Request) => {
    const name = nameOf(request);
    if (name === "tempo_set") become({ revision: state.revision + 1 });
    if (name === "transport_stop") become({ on: false });
    if (name !== "transport_toggle") return;
    if (!state.on) started.add(request);
    become({ on: !state.on });
  };
  /** いちばん古い依頼を実行して、答える。 */
  const reply = async () => {
    const [request] = app.execute.mock.calls[answered] ?? [];
    if (request === undefined) return;
    answered += 1;
    const isRefused = isStale(request);
    if (!isRefused) execute(request);
    await app.answer(isRefused ? refused("stale") : { ok: true, view: shown() });
    await settle();
  };
  return { app, shown, become, started, reply };
}

/**
 * 鳴っている画面で、待つもののないときに押したスペースキー (止めるつもり) のうち、送った依頼が音を出したものの数。`presses` は、
 * そう押した数。ほかの誰かは、止める・編集する・別の曲を開く。
 */
export async function playSpaces(seed: number): Promise<{ presses: number; mistaken: number }> {
  const roll = dice(seed);
  const { app, shown, become, started, reply } = songApp();
  let screen = shown();
  const meantStop: Promise<Delivery>[] = [];
  const actions: (() => unknown)[] = [
    () => {
      const isStop = screen.runtime.transport.playing && isIdle(app.outbox.pending());
      const delivery = press(app, { type: "transport_toggle" }, screen);
      if (isStop) meantStop.push(delivery);
    },
    () => void press(app, { type: "tempo_set", bpm: 100 }, screen),
    reply,
    () => {
      screen = shown();
    },
    () => {
      app.advance(PATIENCE_MS / 2);
    },
    () => {
      become({ on: false });
    },
    () => {
      become({ on: false, revision: shown().revision + 1 });
    },
    () => {
      become({ on: roll(2) === 0, document: Number(shown().document.split(".")[1]) + 1, revision: 1 });
    },
  ];
  for (let step = 0; step < 40; step += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 1 歩ずつ
    await actions[roll(actions.length)]?.();
    // oxlint-disable-next-line no-await-in-loop -- 1 歩ずつ
    await settle();
  }
  for (let turn = 0; turn < 50; turn += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ
    await reply();
  }
  const done = await Promise.all(meantStop);
  return {
    presses: done.length,
    mistaken: done.filter((delivery) => delivery.sent && started.has(delivery.request)).length,
  };
}
