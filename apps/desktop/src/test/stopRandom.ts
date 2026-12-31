// 停止と、ほかの依頼と、答えを、決まった乱数の順に起こす (src/logic/outboxStop.test.ts)。
import { vi } from "vitest";
import type { SentCommand } from "../logic/action";
import { ANSWER_TIMEOUT_MS } from "../logic/courier";
import { PATIENCE_MS } from "../logic/hurry";
import type { Pending } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import { believedOf, commandsRequest } from "../logic/request";
import type { Request, View } from "../types";
import { at, ok, outboxApp, refused } from "./outboxHarness";

type App = ReturnType<typeof outboxApp>;

/** 曲が鳴っている (`on`) 表示。 */
export const playing = (revision: number, on = true): View => {
  const seen = at(revision);
  return { ...seen, runtime: { ...seen.runtime, transport: { ...seen.runtime.transport, playing: on } } };
};
/** 画面の操作と同じに、Command を 1 つ送る。 */
export const press = ({ outbox }: App, command: SentCommand, seen: View = playing(1)) =>
  outbox.send(seen, (base) => commandsRequest([command], believedOf(base)), false, true, command.type);
export const nameOf = (request: Request): string => (request.op === "dispatch" ? request.command.type : request.op);
/** 列が、進めるところまで進む。 */
export const settle = () => vi.waitFor(() => Promise.resolve());

/** 決まった順の乱数。 */
export const dice = (seed: number) => {
  let state = seed * 7919;
  return (sides: number) => {
    state = (state * 48_271) % 2_147_483_647;
    return state % sides;
  };
};

/** 押した番号を、送った依頼から読めるようにする: 編集はテンポ、起動はシーンの ID。 */
const numberIn = (request: Request): number => {
  if (request.op !== "dispatch") return 0;
  const { command } = request;
  if (command.type === "tempo_set") return command.bpm;
  return command.type === "scene_launch" && typeof command.scene === "object" ? command.scene.id : 0;
};

interface Played {
  /** 押した停止ごとに、送るまでにかかった時間 (ミリ秒)。送られなかったら null。 */
  waits: (number | null)[];
  /** 停止より前に押したのに、停止のあとに送られた起動。 */
  revived: number[];
  /** 停止よりあとに押したのに、停止より先に送られた起動。 */
  early: number[];
  /** 押した順の編集と、送った順の編集。 */
  edits: { pressed: number[]; sent: number[] };
  /** 行く末の分からない依頼 (時計と答えが止まっても残るもの)。 */
  left: Pending & { timers: number };
}

/** いつ起きたか (時計と、押した番号)。 */
interface Moment {
  at: number;
  time: number;
}

/** 停止と起動の、押した順と送った順を見比べる。同じ停止は見分けられないので、押した順に送られるものとして数える。 */
function compared(stops: readonly Moment[], launches: readonly number[], sent: readonly (Moment & { name: string })[]) {
  const passed = sent.flatMap(({ name }, index) => (name === "transport_stop" ? [index] : []));
  const isLaunch = (one: Moment) => launches.includes(one.at);
  const [revived, early]: [number[], number[]] = [[], []];
  const waits = stops.map((stop, order) => {
    const index = passed[order];
    const one = index === undefined ? undefined : sent[index];
    if (index === undefined || one === undefined) return null;
    for (const { at: own } of sent.slice(index).filter((each) => isLaunch(each))) if (own < stop.at) revived.push(own);
    for (const { at: own } of sent.slice(0, index).filter((each) => isLaunch(each))) if (own > stop.at) early.push(own);
    return one.time - stop.time;
  });
  return { waits, revived, early };
}

const passes = (revision: number) => ok(1, { sequence: String(revision) });

/** `rough` なら、10 秒で諦める依頼と、「古い」という断りも起こす: 待っていた依頼は、停止のほかは捨てられる。 */
export async function playStops(seed: number, rough: boolean): Promise<Played> {
  const roll = dice(seed);
  const app = outboxApp();
  const stops: Moment[] = [];
  const edits: number[] = [];
  const launches: number[] = [];
  const times: number[] = [];
  let time = 0;
  let answered = 0;
  /** 列を進めて、いま送られたものに、いまの時刻を付ける。 */
  const seen = async () => {
    await settle();
    while (times.length < app.execute.mock.calls.length) times.push(time);
  };
  const pass = async (ms: number) => {
    time += ms;
    app.advance(ms);
    await seen();
  };
  const reply = async (outcome: (revision: number) => Outcome) => {
    if (app.execute.mock.calls.length === answered) return;
    answered += 1;
    await app.answer(outcome(answered + 1));
    await seen();
  };
  const TICK = PATIENCE_MS / 2;
  const actions: ((own: number) => Promise<void>)[] = [
    (own) => {
      edits.push(own);
      void press(app, { type: "tempo_set", bpm: own });
      return seen();
    },
    (own) => {
      launches.push(own);
      void press(app, { type: "scene_launch", scene: { id: own } });
      return seen();
    },
    (own) => {
      stops.push({ at: own, time });
      void press(app, { type: "transport_stop" });
      return seen();
    },
    () => reply(passes),
    () => pass(TICK),
    () => reply(rough ? () => refused("stale") : passes),
    // 諦める直前まで進める。停止を待たせすぎない確かめは、刻みでする。
    async () => {
      if (!rough) return;
      await pass(TICK);
      await pass(TICK);
      await pass(ANSWER_TIMEOUT_MS - 3 * TICK);
    },
  ];
  for (let own = 1; own <= 40; own += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 1 歩ずつ
    await actions[roll(actions.length)]?.(own);
  }
  await pass(TICK);
  await pass(TICK);
  const left = () => ({ ...app.outbox.pending(), timers: app.pending() });
  // 送ったものは 40 まで。答え終われば、列は空になる。
  for (let turn = 0; turn < 50 && left().unanswered + left().queued > 0; turn += 1) {
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ
    await reply(passes);
  }
  const sent = app.execute.mock.calls.map(([request], index) => ({
    name: nameOf(request),
    at: numberIn(request),
    time: times[index] ?? time,
  }));
  return {
    ...compared(stops, launches, sent),
    edits: { pressed: edits, sent: sent.filter(({ name }) => name === "tempo_set").map((one) => one.at) },
    left: left(),
  };
}
