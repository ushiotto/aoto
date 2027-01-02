// クリップの欄で押した操作の性質テスト (src/logic/kept.test.ts) の土台: 本物の状態機械・中身の持ち主・入口・送る列と、アプリ役・CLI 役。
// 読みの答え・依頼の答え・知らせが、別々に、遅れて届く。欄には、そのあいだ、前の中身が出ていることがある。
import { createEditor } from "../logic/editor";
import { createOpenClip } from "../logic/openClip";
import { createOutbox, type Delivery } from "../logic/outbox";
import type { Outcome } from "../logic/refusal";
import { INITIAL_SESSION, sessionReducer, type SessionEvent } from "../logic/session";
import type { ClipId, Request, View } from "../types";
import { clipOf } from "./appRole";
import { tick } from "./closeHarness";
import { ACTIONS, IDS, keptApp, noteOf, notesOf, refusal, type Make, type Press } from "./keptApp";
import { createOpened } from "./summary";

export function keptWorld() {
  const problems: string[] = [];
  /** ほかの誰かが最後に変えたあとの revision。 */
  let foreign = 0;
  const counts = { sent: 0, kept: 0, stale: 0, unsent: 0, cleared: 0 };
  const app = keptApp();
  const opened = createOpened();
  const reads: { id: ClipId; read: Outcome | null; resolve: (outcome: Outcome) => void }[] = [];
  const wire: { request: Request; outcome: Outcome | null; resolve: (outcome: Outcome) => void }[] = [];
  const news: View[] = [];
  const timers = new Set<() => void>();
  const presses = new Map<Request, Press>();
  /** 断りが届いているところ: 待っていた依頼は、送らずに片づく。 */
  const now = { refusing: false };
  let state = sessionReducer(INITIAL_SESSION, { kind: "loaded", view: opened.show(app.view()) });

  const after = (_: number, run: () => void) => {
    timers.add(run);
    return () => {
      timers.delete(run);
    };
  };
  const owner = createOpenClip({
    read: (request) =>
      new Promise((resolve) => {
        reads.push({ id: clipOf(request) ?? 0, read: null, resolve });
      }),
    after,
    opened: (read) => {
      editor.opened(read);
      emit({ kind: "opened", view: read });
    },
    unread: (why) => {
      emit({ kind: "unopened", why });
    },
  });
  const outbox = createOutbox({
    withClip: owner.forSending,
    withLine: (view) => Promise.resolve(view),
    withLists: (view) => Promise.resolve(view),
    after: () => () => {},
    waiting: () => {},
    execute: async (request) => {
      counts.sent += 1;
      const press = presses.get(request);
      const id = request.op === "dispatch" ? noteOf(request.command) : null;
      if (press && id !== null && !press.notes.has(id)) problems.push(`sent for note ${id}, which was not drawn`);
      const outcome = await new Promise<Outcome>((resolve) => {
        wire.push({ request, outcome: null, resolve });
      });
      return outcome.ok ? { ok: true, view: owner.seen(outcome.view) } : outcome;
    },
  });
  /** これから作る依頼の、押したところ。 */
  let pressed: Press | null = null;
  const editor = createEditor({
    after,
    now: () => 0,
    changed: () => {},
    outbox: {
      replace: outbox.replace,
      send: (seen, build, fresh) => {
        const own = pressed;
        const marked = (base: View) => {
          const request = build(base);
          if (own && request !== null && typeof request === "object" && "op" in request) presses.set(request, own);
          return request;
        };
        return outbox.send(seen, marked, fresh);
      },
    },
  });

  function emit(event: SessionEvent) {
    state = sessionReducer(state, event);
    owner.want(state.view, state.selected);
  }
  const hear = (incoming: View) => {
    const seen = owner.seen(incoming);
    editor.heard(seen);
    emit({ kind: "external", view: seen, request: { op: "show" } });
  };
  const show = (delivery: Delivery) => {
    if (!delivery.sent) {
      counts.unsent += 1;
      if (delivery.why === undefined && !now.refusing) problems.push("an operation was lost without a word");
      return;
    }
    const { outcome, request, dropped } = delivery;
    if (outcome.ok) emit({ kind: "ran", line: null, request, view: outcome.view, dropped });
    else news.push(opened.show(app.view()));
  };
  /** 欄に出ているものへの操作。 */
  const press = (make: Make) => {
    const { view: shown, drawn } = state;
    const open = drawn?.project.open;
    if (shown === null || drawn === null || !open) return;
    const notes = notesOf(drawn.project, open.id);
    const action = make(open.id, notes);
    if (action === null) return;
    const kept = drawn !== shown;
    if (kept) counts.kept += 1;
    pressed = { clip: open.id, notes: new Set(notes.map(({ id }) => id)), revision: drawn.revision, kept };
    editor.run(drawn, action, show, kept);
    pressed = null;
  };
  /** アプリが依頼を実行する。 */
  const perform = (request: Request): Outcome => {
    if (request.op !== "dispatch") return refusal("rejected");
    const own = presses.get(request);
    if (request.expected_revision !== app.revision()) {
      counts.stale += 1;
      // 欄が前の中身を出していたときは、自分の編集のあとでも断られてよい: 見ていたものだけを前提にする。
      if (own?.kept === false && foreign <= own.revision) problems.push("refused as stale after one's own edits only");
      return refusal("stale");
    }
    const { command } = request;
    const id = own?.clip ?? 0;
    if (command.type === "notes_clear") {
      counts.cleared += 1;
      const unseen = app.notes(id).filter((one) => own?.notes.has(one.id) !== true);
      if (unseen.length > 0) problems.push(`cleared ${unseen.length} notes that were not drawn (kept: ${own?.kept})`);
    }
    return app.perform(command, id) ? { ok: true, view: opened.show(app.view()) } : refusal("rejected");
  };

  const world = {
    problems,
    counts,
    act: (which: number) => {
      press(ACTIONS[which % ACTIONS.length] ?? (() => null));
    },
    select(row: number) {
      emit({ kind: "selected", at: { track: 10, scene: row + 1 } });
    },
    /** CLI が変える。知らせは、あとで届くか、届かない。 */
    outside(row: number, told: boolean) {
      const id = IDS[row] ?? 50;
      if (!told || !app.undo()) app.change(id, (notes) => [...notes, app.fresh(70)]);
      foreign = app.revision();
      const changed = opened.show(app.view());
      if (told) news.push(changed);
    },
    serve() {
      const [sent] = wire;
      if (sent !== undefined) sent.outcome ??= perform(sent.request);
    },
    async answer() {
      world.serve();
      const sent = wire.shift();
      if (sent?.outcome === null || sent === undefined) return;
      now.refusing = !sent.outcome.ok;
      sent.resolve(sent.outcome);
      await tick();
      now.refusing = false;
    },
    async read(at: number, refused: boolean) {
      const [one] = reads.splice(at % Math.max(1, reads.length), 1);
      one?.resolve(refused ? refusal("rejected") : (one.read ?? opened.read(app.view(), one.id)));
      await tick();
    },
    /** 読みが、アプリに届く (答えは、まだ届かない)。 */
    reach(at: number) {
      const one = reads[at % Math.max(1, reads.length)];
      if (one !== undefined) one.read ??= opened.read(app.view(), one.id);
    },
    hear(at: number) {
      const [incoming] = news.splice(at % Math.max(1, news.length), 1);
      if (incoming !== undefined) hear(incoming);
    },
    async wait() {
      for (const run of Array.from(timers)) if (timers.delete(run)) run();
      await tick();
    },
    /** でたらめに 1 つ起こす。`pick(n)` は、0 以上 n 未満の整数。`calm` なら、ほかの誰も変えない。 */
    async happen(pick: (sides: number) => number, calm = false) {
      const which = pick(100);
      if (which < 34) world.act(pick(5));
      else if (which < 46) world.select(pick(2));
      else if (which < 54 && !calm) world.outside(pick(2), which < 51);
      else if (which < 60) world.serve();
      else if (which < 74) await world.answer();
      else if (which < 80) world.reach(pick(3));
      else if (which < 90) await world.read(pick(3), which < 82);
      else if (which < 97) world.hear(pick(3));
      else await world.wait();
    },
  };
  return world;
}
