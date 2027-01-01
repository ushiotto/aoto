// 画面と CLI が同じアプリを同時に動かすとき: 表示の順序、依頼の前提、断られたあとの読み直し、途中で消えた対象。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Refusal } from "../types";
import {
  answering,
  applying,
  audioAsked,
  expectedRevisions,
  external,
  holdNextAnswer,
  lastRequest,
  live,
  NEXT_DOC,
  own,
  reads,
  renderApp,
  requests,
  seen,
  serve,
  strictly,
} from "./appHarness";
import { settled } from "./chainHarness";
import { releasePointerCapture } from "./pointerCapture";
import { clip, note, project, track, view } from "./fixtures";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

const tempo = (bpm: number) => project({ tempo: bpm });
const faster = () => screen.getByRole("button", { name: "テンポを上げる" });
const status = () => screen.getByRole("contentinfo").textContent;
/** これまでに送った依頼の、答えの届き方。まだ届いていないものは `incomplete` (`settledResults` は、それも数える)。 */
const answers = () => vi.mocked(api.execute).mock.settledResults.map((one) => one.type);
const ANSWERED = ["fulfilled", "fulfilled", "fulfilled", "fulfilled", "fulfilled"];

// レビュー (#77、#84): 届いた順に表示を置き換えていたので、応答と external_change が逆の順で届くと、古い表示が残っていた。
test("an answer that arrives after a newer change from the CLI does not put the older state back", async () => {
  const user = await renderApp();
  answering({ project: tempo(121), revision: 1 });
  const deliver = holdNextAnswer();
  await user.click(faster());
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  // そのあとで CLI がテンポを 140 にし、その通知が、先の応答より早く届く。
  external({ project: tempo(140), revision: 2 }, { op: "dispatch", command: { type: "tempo_set", bpm: 140 } });
  expect(await screen.findByText("140.00")).toBeDefined();

  expect(answers()).toContain("incomplete");
  deliver();
  // 画面が、遅れた答えを採り終えるまで。長く止めたときに下の帯に出る「応答待ち…」も、ここで消えている。
  await settled();
  // 起動時の show と audio_status と midi_status と keys、それに、この依頼。音声を余分に読んでいれば、ここで数が合わない。
  expect(answers()).toEqual(ANSWERED);
  expect(audioAsked()).toEqual(["audio_status"]);
  // 古い応答 (121) で上書きしない。下の帯も、いちばん新しい操作のまま。
  expect(screen.getByText("140.00")).toBeDefined();
  expect(screen.queryByText("121.00")).toBeNull();
  expect(status()).toContain("$ aoto --live tempo-set 140");
  expect(status()).toContain("ok · CLI から");
});

test("a late answer about the previous document is not drawn over the new one", async () => {
  const user = await renderApp();
  // 前の文書での編集 (revision 50 まで進んでいた)。応答が届く前に、CLI が新規にする (revision は 0 に戻る)。
  answering({ project: tempo(121), revision: 50 });
  const deliver = holdNextAnswer();
  await user.click(faster());
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  external({ document: NEXT_DOC, project: project({ tempo: 90, tracks: [] }), revision: 0 }, { op: "new" });
  expect(await screen.findByText("90.00")).toBeDefined();

  expect(answers()).toContain("incomplete");
  deliver();
  await settled();
  // 文書が替わっても、音声は読み直さない (起動時の show と audio_status と midi_status と keys、それに、この依頼)。
  expect(answers()).toEqual(ANSWERED);
  expect(audioAsked()).toEqual(["audio_status"]);
  expect(screen.getByText("90.00")).toBeDefined();
  expect(screen.queryByText("121.00")).toBeNull();
  expect(screen.queryByRole("button", { name: /Bass/u })).toBeNull();
  // 次の操作は、いまの文書と、その revision を前提にする。
  await user.click(faster());
  expect(lastRequest()).toMatchObject({ command: { type: "tempo_set", bpm: 91 }, ...seen(0, NEXT_DOC) });
});

test("a stale answer reloads exactly once, tells the user, and nothing is sent again", async () => {
  const user = await renderApp();
  answering(strictly());
  // CLI がテンポを 140 にした (revision 1)。通知は、まだ画面に届いていない。
  external({ project: tempo(140), revision: 1 }, { op: "show" }, false);
  await user.click(faster());

  expect(
    await screen.findByTitle("画面の外で変更されていたので、実行せずに読み直しました: revision is 1"),
  ).toBeDefined();
  expect(await screen.findByText("140.00")).toBeDefined();
  // 送ったのは最初の 1 つだけ (見ていた revision 0 を前提に)。読み直しは 1 回 (起動時と合わせて 2 回)。
  expect(requests()).toEqual([
    { op: "dispatch", command: { type: "tempo_set", bpm: 121 }, ...seen(0), gesture: own("tempo:0") },
  ]);
  expect(reads()).toBe(2);
  expect(status()).toContain(live("tempo-set 121", 0, own("tempo:0")));

  // 読み直したあとの操作は、読み直した状態を前提にして通る (続いていたジェスチャーも切れている)。
  await user.click(faster());
  expect(lastRequest()).toEqual({
    op: "dispatch",
    command: { type: "tempo_set", bpm: 141 },
    ...seen(1),
    gesture: own("tempo:1"),
  });
  expect(reads()).toBe(2);
});

test("clicks made before the first answer wait their turn and expect what the answer before them produced", async () => {
  await renderApp();
  answering(applying());
  const deliver = holdNextAnswer();
  // 応答を待たずに 3 回押す (画面は、まだ revision 0 を描いている)。
  fireEvent.click(faster());
  fireEvent.click(faster());
  fireEvent.click(faster());
  await vi.waitFor(() => {
    // 起動時の show と audio_status と midi_status と keys、それに、最初の 1 つ。
    expect(vi.mocked(api.execute).mock.calls).toHaveLength(5);
  });
  expect(requests()).toHaveLength(1);
  expect(audioAsked()).toEqual(["audio_status"]);

  deliver();
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(3);
  });
  // 自分の依頼どうしで「古い」と断られない: 前の応答の revision を、次の前提にする。
  expect(expectedRevisions()).toEqual([0, 1, 2]);
  // 3 回押したら、3 つ進む (レビュー #86: 押したときの画面の値から作っていて、121 を 3 回送っていた)。
  expect(requests()).toMatchObject([{ command: { bpm: 121 } }, { command: { bpm: 122 } }, { command: { bpm: 123 } }]);
  await screen.findByText(live("tempo-set 123", 2, own("tempo:0")));
  expect(reads()).toBe(1);
});

// レビュー (#82): CLI が別の文書に替えても、画面のジェスチャーは前の文書のまま続いていた。
test("a gesture does not go on into a document that the CLI opened", async () => {
  const user = await renderApp();
  answering({ revision: 1 });
  await user.click(faster());
  expect(lastRequest()).toMatchObject({ gesture: own("tempo:0") });
  await screen.findByText(live("tempo-set 121", 0, own("tempo:0")));

  // 開いた先の文書は revision 3 で、履歴の末尾に、同じ合言葉 (tempo:0) のジェスチャーが残っているかもしれない。
  external({ document: NEXT_DOC, revision: 3 }, { op: "open", path: "/tmp/other.aoto" });
  await screen.findByText("$ aoto --live open /tmp/other.aoto");
  await user.click(faster());
  expect(lastRequest()).toMatchObject({ gesture: own("tempo:3"), ...seen(3, NEXT_DOC) });
});

test("a note that the CLI deletes in the middle of a drag is not edited: no request leaves the screen", async () => {
  const dragged = note({ id: 100, pitch: 50 });
  const other = note({ id: 101, pitch: 55, start: 2 });
  const riff = (notes: (typeof dragged)[]) => project({ tracks: [track({ clips: [clip({ notes }), null] })] });
  serve(view({ project: riff([dragged, other]) }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Clip 1" }));
  expect(requests()).toHaveLength(1);
  // スロットを押したときのもの (クリップも運べるので、つかむ) は、数えない。
  releasePointerCapture.mockClear();
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));

  const grabbed = await screen.findByRole("button", { name: /^D2 1 拍目のノート/u });
  fireEvent.pointerDown(grabbed, { button: 0, pointerId: 3, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(grabbed, { pointerId: 3, clientX: 65, clientY: 100 });
  expect(await screen.findByRole("button", { name: /^D2 1.5 拍目のノート/u })).toBeDefined();

  // CLI が、つかんでいるノートを消す。並びの同じ位置には、別のノートが残る。
  external({ project: riff([other]), revision: 1 }, { op: "show" });
  await vi.waitFor(() => {
    expect(screen.queryByRole("button", { name: /^D2 /u })).toBeNull();
  });
  const left = screen.getByRole("button", { name: /^G2 2 拍目のノート/u });
  expect(left.className).toBe("note");
  // ポインターを放すのは、描き直したあとの effect。描かれたのを見てから、放されるのを待つ。
  await vi.waitFor(() => {
    expect(releasePointerCapture).toHaveBeenCalledExactlyOnceWith(3);
  });

  fireEvent.pointerUp(left, { pointerId: 3, clientX: 65, clientY: 100 });
  fireEvent.pointerUp(document.body, { pointerId: 3, clientX: 65, clientY: 100 });
  // ピアノロールを開いたときの 1 つだけ。ドラッグからは何も送られていない。
  expect(requests()).toHaveLength(1);
  expect(screen.getByRole("button", { name: /^G2 2 拍目のノート/u })).toBeDefined();
});

// 断りは種類 (kind) で見分ける。文面は読まない。
test.each<{ refusal: Refusal; text: string; read: number }>([
  { refusal: { kind: "rejected", message: "no such track" }, text: "実行できませんでした", read: 1 },
  { refusal: { kind: "stale", message: "moved on" }, text: "実行せずに読み直しました", read: 2 },
  { refusal: { kind: "outcome_unknown", message: "lost" }, text: "もう 1 度は実行せずに読み直しました", read: 2 },
  { refusal: { kind: "protocol_mismatch", message: "v6" }, text: "aoto を更新してください", read: 1 },
  // 実行されたが、書き出しを確かめられなかった: 状態は変わっているので、読み直す。同じ依頼は送り直さない。
  { refusal: { kind: "not_durable", message: "replaced" }, text: "もう 1 度保存してください", read: 2 },
])("a refusal of kind $refusal.kind is shown and reloads only when the state is in doubt", async (row) => {
  const user = await renderApp();
  answering(row.refusal);
  await user.click(screen.getByRole("button", { name: "Undo" }));
  await vi.waitFor(() => {
    expect(status()).toContain(row.text);
  });
  // アプリの英語の文は、ポインターを重ねると出る。
  expect(screen.getByTitle(new RegExp(`${row.refusal.message}$`, "u")).textContent).toContain(row.text);
  expect(requests()).toHaveLength(1);
  await vi.waitFor(() => {
    expect(reads()).toBe(row.read);
  });
  // 読み直しは 1 回だけ。少し待っても増えない。
  await Promise.resolve();
  expect(reads()).toBe(row.read);
});
