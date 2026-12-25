// つまみの値の性質テスト (src/logic/editor.test.ts) の土台: 本物の入口・状態機械・送る列と、アプリ役・CLI 役・時計。
// 依頼が届く・実行される・答えが届く・CLI の知らせが届くを、それぞれ別の時に起こせる。
import { commandsOf, type Action } from "../logic/action";
import type { KnobParam } from "../logic/chain";
import { createEditor } from "../logic/editor";
import { EMPTY_HAND, withHand, type Hand, type TurnEvent } from "../logic/hand";
import { findKnobs, parseOwner, resetKnob, sendKey, stepKnob, type Owner } from "../logic/knobs";
import { createOutbox, type Delivery } from "../logic/outbox";
import { reloadsAfter, type Outcome } from "../logic/refusal";
import { isNewer } from "../logic/viewOrder";
import type { Request, View } from "../types";
import { editorApp, nameOf, START, valueIn, type Origin } from "./editorApp";

const EQ = 1006;
export const SATURATOR = 1007;
interface Target {
  owner: Owner;
  params: readonly KnobParam[];
}
/** 掴めるもの: EQ のハンドル (2 つの値)、同じ値のつまみ、別の値のつまみ、別のデバイスのつまみ、センド。 */
export const TARGETS: readonly Target[] = [
  { owner: EQ, params: ["eq_bell1_hz", "eq_bell1_db"] },
  { owner: EQ, params: ["eq_bell1_db"] },
  { owner: EQ, params: ["eq_bell1_q"] },
  { owner: SATURATOR, params: ["sat_drive_db"] },
  { owner: SATURATOR, params: ["sat_output_db"] },
  { owner: sendKey(10, 20), params: ["level_db"] },
];

const VALUES = TARGETS.flatMap(({ owner, params }) => params.map((param) => ({ owner, param })));

export type Refuse = "rejected" | "outcome_unknown";

/** 画面 1 つと、アプリ 1 つと、CLI。`problems` に、破られた決まりがたまる。 */
export function editorWorld() {
  const problems: string[] = [];
  /** 画面にまだ届いていない、CLI の変更と読み直しの表示。 */
  const news: View[] = [];
  const app = editorApp(problems, (changed) => {
    news.push(changed);
  });
  const screen: { view: View; hand: Hand } = { view: START, hand: EMPTY_HAND };
  /** 出来事の数、ミリ秒、画面が最後に CLI の変更を知った時。 */
  const clock = { events: 0, ms: 0, heard: 0 };
  /** 送られて、まだ答えていない依頼 (0 か 1)。`outcome` は、アプリが実行していれば、その結果。 */
  const wire: { request: Request; outcome: Outcome | null; resolve: (outcome: Outcome) => void }[] = [];
  const origins = new Map<Request, Origin>();
  /** 断られた時と、その依頼の値 (読み直しになる断りなら null: どの値も)。 */
  const refusals: { at: number; touches: readonly string[] | null }[] = [];
  const drags = new Map<string, { began: number; saw: number; interrupted: number }>();
  /** 画面が最後に頼んだ値。 */
  const wished = new Map<string, number>();
  const counts = { sent: 0, refused: 0, stale: 0 };
  /** いま起こしている操作のドラッグ。 */
  const current: { grip: string | null } = { grip: null };

  /** 値の名前 (`<持ち主>:<パラメータ>`) の持ち主が、画面の知っているかぎり、まだあるか。 */
  const isThere = (name: string) => {
    const owner = parseOwner(name.slice(0, name.lastIndexOf(":")));
    return owner !== null && findKnobs(screen.view.project, owner) !== null;
  };

  /** 送られた瞬間に、送ってよいものだったかを確かめる。 */
  const check = ({ touches, began, made }: Origin) => {
    const names = touches.join(" ");
    if (refusals.some((past) => began < past.at && (past.touches ?? touches).some((name) => touches.includes(name))))
      problems.push(`sent after a refusal: ${names}`);
    if (made < clock.heard) problems.push(`sent after a change from elsewhere: ${names}`);
    if (touches.some((name) => !isThere(name))) problems.push(`sent to something the screen knows is gone: ${names}`);
  };

  const outbox = createOutbox({
    after: () => () => {},
    waiting: () => {},
    execute: (request) => {
      counts.sent += 1;
      const origin = origins.get(request);
      if (origin !== undefined) check(origin);
      return new Promise((resolve) => {
        wire.push({ request, outcome: null, resolve });
      });
    },
  });

  const editor = createEditor({
    now: () => clock.ms,
    changed: (hand) => {
      const newest = hand.edits.at(-1);
      if (newest !== undefined && newest !== screen.hand.edits.at(-1))
        for (const { param, value } of newest.values) wished.set(nameOf(newest.owner, param), Math.fround(value));
      screen.hand = hand;
    },
    outbox: {
      send: outbox.send,
      replace: (seen, what, build) => {
        const { grip } = current;
        const start = { began: clock.events, saw: screen.view.revision, ...drags.get(grip ?? "") };
        const origin: Origin = { grip, ...start, made: clock.events, touches: what.touches };
        return outbox.replace(seen, what, (base) => {
          const request = build(base);
          if (request !== null) origins.set(request, origin);
          return request;
        });
      },
    },
  });

  const see = (incoming: View) => {
    if (isNewer(incoming, screen.view)) screen.view = incoming;
  };
  const show = (delivery: Delivery) => {
    if (!delivery.sent) return;
    if (delivery.outcome.ok) see(delivery.outcome.view);
    else if (reloadsAfter(delivery.outcome.refusal)) {
      editor.endGesture();
      news.push(app.now.view);
    }
  };
  const interrupt = () => {
    for (const drag of drags.values()) drag.interrupted += 1;
  };
  /** 画面のボタンかキーの操作。 */
  const press = (action: Action) => {
    interrupt();
    current.grip = null;
    editor.run(screen.view, action, show);
  };
  const answerTo = (request: Request, refuse: Refuse | null, done: Outcome | null): Outcome => {
    if (refuse === "outcome_unknown" || (refuse !== null && done === null))
      return { ok: false, refusal: { kind: refuse, message: "no" } };
    return done ?? app.perform(request, origins.get(request));
  };

  return {
    problems,
    counts: () => ({ ...counts, ...app.counts }),
    clock,
    screen,
    app,
    interrupt,
    press,
    grab(grip: string, target: Target, pointer: readonly number[]) {
      drags.set(grip, { began: clock.events, saw: screen.view.revision, interrupted: 0 });
      editor.turn(screen.view, { kind: "press", grip, ...target, pointer }, show);
    },
    turn(event: Exclude<TurnEvent, { kind: "press" }>) {
      current.grip = event.grip;
      editor.turn(screen.view, event, show);
    },
    nudge({ owner, params: [param] }: Target, direction: 1 | -1) {
      if (param !== undefined) press(stepKnob(owner, param, direction, false));
    },
    reset({ owner, params }: Target) {
      const together = params.flatMap((param) => commandsOf(resetKnob(owner, param), screen.view.project));
      if (together.length > 0) press({ together });
    },
    async save() {
      interrupt();
      editor.endGesture();
      const { document, revision } = screen.view;
      const request: Request = { op: "save", path: null, expected_document: document, expected_revision: revision };
      const delivery = await outbox.send(screen.view, () => request, true);
      editor.answered(delivery);
      show(delivery);
    },
    /** 届いている依頼を、アプリが実行する (答えは、まだ画面に届かない)。 */
    execute() {
      const [sent] = wire;
      if (sent !== undefined) sent.outcome ??= app.perform(sent.request, origins.get(sent.request));
    },
    /** 答えが画面に届く。`refuse` なら、断られた・実行されたか分からない。 */
    answer(refuse: Refuse | null) {
      const sent = wire.shift();
      if (sent === undefined) return;
      const outcome = answerTo(sent.request, refuse, sent.outcome);
      if (!outcome.ok) {
        counts[outcome.refusal.kind === "stale" ? "stale" : "refused"] += 1;
        const touches = reloadsAfter(outcome.refusal) ? null : (origins.get(sent.request)?.touches ?? []);
        // この出来事までに始めた操作は、もう送らない。
        refusals.push({ at: clock.events + 1, touches });
      }
      sent.resolve(outcome);
    },
    /** 画面に、CLI の変更の知らせが 1 つ届く。順番は、入れ替わることがある (`pick` は 0 以上 1 未満)。 */
    hear(pick: number) {
      const [incoming] = news.splice(Math.floor(pick * news.length), 1);
      if (incoming === undefined) return;
      if (isNewer(incoming, screen.view) && incoming.revision !== screen.view.revision) clock.heard = clock.events;
      editor.heard(incoming);
      see(incoming);
    },
    busy: () => wire.length > 0 || news.length > 0 || outbox.pending().queued > 0,
    /** すべて片付いたあとの確かめ: 画面とアプリが同じ値で、待っているものはない。`last` なら、最後に頼んだ値とも同じ。 */
    verify(last: boolean) {
      const shown = withHand(screen.hand, screen.view.project);
      for (const { owner, param } of VALUES) {
        const inApp = valueIn(app.now.view.project, owner, param);
        if (valueIn(shown, owner, param) !== inApp) problems.push(`the screen and the app differ: ${param}`);
        const wish = wished.get(nameOf(owner, param)) ?? inApp;
        if (last && wish !== inApp) problems.push(`the last value asked for was ${wish}, not ${inApp}: ${param}`);
      }
      if (screen.hand.edits.length > 0) problems.push("an answered value is still held");
      for (const [grip, { interrupted }] of drags) {
        const steps = app.steps.get(grip) ?? 0;
        if (steps > 1 + interrupted) problems.push(`${grip} became ${steps} undo steps`);
      }
      if (app.shared()) problems.push("two gestures share one undo step");
    },
  };
}
