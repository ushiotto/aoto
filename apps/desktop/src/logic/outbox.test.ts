import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { outboxApp as app } from "../test/outboxHarness";
import type { Request, View } from "../types";
import type { Outcome } from "./refusal";
import { believedOf, commandsRequest, type OutsideRequest } from "./request";

const DOC = "00000000000000a1.0";
const NEXT_DOC = "00000000000000a1.1";
/** revision `revision` の表示。通し番号は、言わなければ revision と同じ (編集のたびに 1 つ進む)。 */
const at = (revision: number, overrides: Partial<View> = {}): View =>
  view({ document: DOC, revision, sequence: String(revision), ...overrides });
const ok = (revision: number, overrides: Partial<View> = {}): Outcome => ({ ok: true, view: at(revision, overrides) });
const refused = (kind: "stale" | "rejected"): Outcome => ({ ok: false, refusal: { kind, message: kind } });
const undo = (base: View) => commandsRequest([{ type: "undo" }], believedOf(base));
/** いまのテンポから 1 上げる (相対的な操作)。 */
const faster = (base: View) => commandsRequest([{ type: "tempo_set", bpm: base.project.tempo + 1 }], believedOf(base));
const tempo = (bpm: number) => ({ project: { ...view().project, tempo: bpm } });

test("a request sent while nothing is pending expects what the screen showed", async () => {
  const { outbox, answer, expectations } = app();
  const first = outbox.send(at(4), undo);
  await answer(ok(5));
  await expect(first).resolves.toMatchObject({ sent: true, outcome: { ok: true }, dropped: 0 });
  // 答えが返ったあとの操作は、そのとき画面に出ていたものを前提にする (外から 9 まで進んでいた)。
  const second = outbox.send(at(9), undo);
  await answer(ok(10));
  await second;
  expect(expectations()).toEqual([4, 9]);
});

test("requests go out one at a time, each expecting what the one before it produced", async () => {
  const { outbox, execute, answer, expectations } = app();
  // 3 つとも、画面が revision 4 を描いているあいだに出した。
  const all = Promise.all([outbox.send(at(4), undo), outbox.send(at(4), undo), outbox.send(at(4), undo)]);
  await answer(ok(5));
  expect(execute).toHaveBeenCalledTimes(1);
  // 通らなかった依頼は何も変えないので、次も同じ前提。
  await answer(refused("rejected"));
  await answer(ok(6));
  await all;
  expect(expectations()).toEqual([4, 5, 5]);
});

// レビュー (#86): 3 つとも、押したときの画面の値 (120) から作っていたので、3 回押しても 121 が 3 回送られていた。
test("a relative action is computed from what the request before it produced, not from the screen it was pressed on", async () => {
  const { outbox, execute, answer } = app();
  const all = Promise.all([outbox.send(at(4), faster), outbox.send(at(4), faster), outbox.send(at(4), faster)]);
  await answer(ok(5, tempo(121)));
  await answer(ok(6, tempo(122)));
  await answer(ok(7, tempo(123)));
  await all;
  expect(execute.mock.calls.map(([request]) => request)).toMatchObject([
    { command: { bpm: 121 }, expected_revision: 4 },
    { command: { bpm: 122 }, expected_revision: 5 },
    { command: { bpm: 123 }, expected_revision: 6 },
  ]);
});

// レビュー (#86): 答えを待つあいだに押した操作は、どの画面を見て押したかに関係なく、自分の前の依頼の答えを前提にしていた。
// CLI の変更が先に描かれ、それを見て押した操作が、見ていない revision を前提にして、古い値で上書きしていた。
test("an action pressed on a view newer than the pending chain expects that view", async () => {
  const { outbox, answer, execute } = app();
  // revision 4 を見て ＋。答えを待つあいだに CLI がテンポを 140 にし (revision 6、通し番号 6)、それが先に描かれた。
  const mine = outbox.send(at(4), faster);
  const pushed = at(6, tempo(140));
  const onPushed = outbox.send(pushed, faster);
  // 続けてもう 1 つ (画面はまだ CLI の表示のまま)。これは、いま始めたつながりの続き。
  const again = outbox.send(pushed, faster);
  // 自分の最初の依頼は、CLI より前に通っていた (revision 5)。
  await answer(ok(5, tempo(121)));
  await answer(ok(7, tempo(141)));
  await answer(ok(8, tempo(142)));
  await Promise.all([mine, onPushed, again]);
  expect(execute.mock.calls.map(([request]) => request)).toMatchObject([
    { command: { bpm: 121 }, expected_revision: 4 },
    // 自分の答え (5) ではなく、見て押した表示 (6) が前提。値も、そこから。
    { command: { bpm: 141 }, expected_revision: 6 },
    { command: { bpm: 142 }, expected_revision: 7 },
  ]);
});

test("an action pressed while the screen is behind the answers continues the chain", async () => {
  const { outbox, answer, expectations } = app();
  const first = outbox.send(at(4), undo);
  await answer(ok(5));
  await first;
  // 答え (revision 5) は返ったが、画面はまだ 4 を描いている。そこで押した操作は、続き。
  const second = outbox.send(at(4), undo);
  await answer(ok(6));
  await second;
  expect(expectations()).toEqual([4, 5]);
});

test("an action pressed on another document starts from that document", async () => {
  const { outbox, answer, execute } = app();
  const mine = outbox.send(at(4), undo);
  // CLI が別の文書を開き、それが描かれた。通し番号が古くても (アプリの立ち上げ直し)、前の文書の続きにはしない。
  const other = at(0, { document: "00000000000000b2.0", sequence: "0" });
  const onOther = outbox.send(other, undo);
  await answer(ok(5));
  await answer(ok(1, { document: "00000000000000b2.0" }));
  await Promise.all([mine, onOther]);
  expect(execute.mock.calls.at(1)?.[0]).toMatchObject({
    expected_document: "00000000000000b2.0",
    expected_revision: 0,
  });
});

test("after a stale answer nothing queued behind it is sent, and the answer says how many", async () => {
  const { outbox, execute, answer } = app();
  const first = outbox.send(at(4), undo);
  const second = outbox.send(at(4), undo);
  // 保存も、待っていたなら送らない。
  const save = outbox.send(at(4), (): Request => ({ op: "save", path: null, expected_revision: 4 }), true);
  await answer(refused("stale"));
  await expect(first).resolves.toMatchObject({ sent: true, outcome: { ok: false }, dropped: 2 });
  await expect(second).resolves.toEqual({ sent: false });
  await expect(save).resolves.toEqual({ sent: false });
  expect(execute).toHaveBeenCalledTimes(1);
  // 読み直したあとの操作は、また送られる。
  const later = outbox.send(at(7), undo);
  await answer(ok(8));
  await expect(later).resolves.toMatchObject({ sent: true, dropped: 0 });
});

test("a request made for the previous document is not sent to the next one, and is counted", async () => {
  const { outbox, execute, answer } = app();
  const opened = outbox.send(at(4), (base): Request => ({ op: "new", expected_document: base.document }), true);
  const edit = outbox.send(at(4), undo);
  await answer(ok(0, { document: NEXT_DOC, sequence: "5" }));
  await expect(opened).resolves.toMatchObject({ sent: true, dropped: 1 });
  await expect(edit).resolves.toEqual({ sent: false });
  expect(execute).toHaveBeenCalledTimes(1);
});

test("a file request expects exactly what was confirmed, even behind a pending edit", async () => {
  const { outbox, answer, expectations } = app();
  const edit = outbox.send(at(4), undo);
  // 「捨ててよいか」を確かめたのは revision 4。自分の編集が 5 に進めても、4 のまま送って断らせる。
  const replace = outbox.send(at(4), (base): Request => ({ op: "new", expected_revision: base.revision }), true);
  await answer(ok(5));
  await answer(refused("stale"));
  await Promise.all([edit, replace]);
  expect(expectations()).toEqual([4, 4]);
});

test("an action that has nothing to send any more is skipped, and the next one goes on", async () => {
  const { outbox, execute, answer } = app();
  const first = outbox.send(at(4), undo);
  const gone = outbox.send(at(4), () => null);
  const third = outbox.send(at(4), undo);
  await answer(ok(5));
  await answer(ok(6));
  await expect(first).resolves.toMatchObject({ dropped: 0 });
  // 前の依頼の結果は、これを知らせない。
  await expect(gone).resolves.toEqual({ sent: false, why: "gone" });
  await expect(third).resolves.toMatchObject({ sent: true });
  expect(execute).toHaveBeenCalledTimes(2);
});

// レビュー (#90): 画面は revision 1 のまま、CLI が 2 に進めた (知らせは、まだ描かれていない)。そこで Restart (設定の依頼。
// 前提は付かない) と、絶対値の編集を押す。Restart の答えは revision 2 の表示を運んでくるが、それは描かれたものではない:
// 編集の前提にしてはいけない (すると、見ていない CLI の編集を、古い値で上書きする)。
test("the answer to a settings request never becomes what a document request expects", async () => {
  const { outbox, answer, execute } = app();
  const shown = at(1);
  const restart = outbox.aside(() => ({ op: "audio_restart" }));
  const edit = outbox.send(shown, (base) => commandsRequest([{ type: "tempo_set", bpm: 90 }], believedOf(base)));
  await answer(ok(2, tempo(140)));
  await answer(refused("stale"));
  await Promise.all([restart, edit]);
  expect(execute.mock.calls.at(1)?.[0]).toMatchObject({ command: { bpm: 90 }, expected_revision: 1 });
  // 答えが返ったあとで押しても、同じ (画面は、まだ 1 を描いている)。
  const later = outbox.send(shown, (base) => commandsRequest([{ type: "tempo_set", bpm: 91 }], believedOf(base)));
  await answer(refused("stale"));
  await later;
  expect(execute.mock.calls.at(2)?.[0]).toMatchObject({ command: { bpm: 91 }, expected_revision: 1 });
});

test("a settings request waits its turn, and what was queued behind a reload is not sent", async () => {
  const { outbox, execute, answer } = app();
  const edit = outbox.send(at(4), undo);
  const set = outbox.aside(() => ({ op: "audio_set", device: "default" }));
  await answer(ok(5));
  expect(execute).toHaveBeenCalledTimes(1);
  await edit;
  // 断られても (種類 `audio`)、読み直しにはならない: うしろの依頼は送る。
  const next = outbox.send(at(5), undo);
  await answer({ ok: false, refusal: { kind: "audio", message: "no such device" } });
  await expect(set).resolves.toMatchObject({ sent: true, request: { op: "audio_set" }, dropped: 0 });
  await answer(ok(6));
  await expect(next).resolves.toMatchObject({ sent: true });
  // 読み直しになった依頼のうしろで待っていた設定の依頼は、送らない。
  const stale = outbox.send(at(4), undo);
  const waiting = outbox.aside(() => ({ op: "audio_restart" }));
  await answer(refused("stale"));
  await expect(stale).resolves.toMatchObject({ dropped: 1 });
  await expect(waiting).resolves.toEqual({ sent: false });
});

// 続けて選んだ設定は、前の依頼が通ったあとの設定から作る。断られた依頼の前の答えは、そのまま残る。
test("a settings request is built when it is sent, from the last settings request that went through", async () => {
  const { outbox, answer } = app();
  const built: (View | null)[] = [];
  const restart = (answered: View | null): OutsideRequest => {
    built.push(answered);
    return { op: "audio_restart" };
  };
  const all = Promise.all([
    outbox.aside(restart),
    outbox.aside(restart),
    outbox.aside(restart),
    outbox.aside(() => null),
  ]);
  await answer(ok(5));
  await answer({ ok: false, refusal: { kind: "audio", message: "no such device" } });
  await answer(ok(6));
  await expect(all).resolves.toMatchObject([{ sent: true }, { sent: true }, { sent: true }, { sent: false }]);
  expect(built).toEqual([null, at(5), at(5)]);
});
