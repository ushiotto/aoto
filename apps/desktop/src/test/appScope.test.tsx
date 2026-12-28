// レビュー (#86): 画面の部品が持つ編集中の状態 (削除の確認、名前の入力、ドラッグ) は、文書が替わったら・対象が
// 動かされたら終わる。前の文書で始めた操作が、替わった先の文書に当たらない。CLI が動かしたものを上書きしない。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { external, NEXT_DOC, renderApp, requests, serve } from "./appHarness";
import { releasePointerCapture } from "./pointerCapture";
import { clip, note, project, track, view } from "./fixtures";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

test("a delete confirmation opened on one document does not stay armed for the next one", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass を消す" }));
  expect(screen.getByRole("alertdialog", { name: "Bass を消しますか" })).toBeDefined();

  // CLI が、同じ名前・同じ ID のトラックを持つ別の文書を開く。
  external({ document: NEXT_DOC, revision: 0 }, { op: "open", path: "/tmp/other.aoto" });
  await vi.waitFor(() => {
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
  expect(screen.queryByRole("button", { name: "Yes" })).toBeNull();
  expect(screen.getByRole("button", { name: "Bass を消す" })).toBeDefined();
  expect(requests()).toEqual([]);
});

test("a name being typed on one document is not carried into the next one", async () => {
  const user = await renderApp();
  await user.dblClick(screen.getByRole("button", { name: "Bass の名前を変える" }));
  await user.keyboard("Sub");
  expect(screen.getByRole("textbox", { name: "Bass の新しい名前" })).toBeDefined();

  external({ document: NEXT_DOC, revision: 0 }, { op: "open", path: "/tmp/other.aoto" });
  await vi.waitFor(() => {
    // (トランスポートの帯の入力欄は、いつもある。見るのは、名前の入力欄。)
    expect(screen.queryByRole("textbox", { name: /の新しい名前$/u })).toBeNull();
  });
  await user.keyboard("{Enter}");
  expect(requests()).toEqual([]);
});

const dragged = note({ id: 100, pitch: 50 });
const other = note({ id: 101, pitch: 60, start: 3 });
const riff = (notes: (typeof dragged)[]) => project({ tracks: [track({ clips: [clip({ notes }), null] })] });

/** クリップを開き、ID 100 のノート (D2、1 拍目) をつかんで 1.5 拍目へ動かしたところ。 */
async function grab() {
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
  return screen.findByRole("button", { name: /^D2 1.5 拍目のノート/u });
}

test("a note that the CLI moves in the middle of a drag is not overwritten: the drag ends and nothing is sent", async () => {
  await grab();
  // CLI が、つかんでいるノートを G2 の 2 拍目へ動かす (同じ ID)。
  const moved = note({ id: 100, pitch: 55, start: 2 });
  external({ project: riff([moved, other]), revision: 1 }, { op: "show" });

  // CLI が動かした先が見える (ドラッグ中の姿で隠さない)。ポインターも放す。
  const shown = await screen.findByRole("button", { name: /^G2 2 拍目のノート/u });
  expect(shown.className).toBe("note chosen");
  expect(screen.queryByRole("button", { name: /^D2 /u })).toBeNull();
  // 放すのは effect で、描かれたあとに走る。ノートが見えた時点では、まだのことがある。
  await vi.waitFor(() => {
    expect(releasePointerCapture).toHaveBeenCalledExactlyOnceWith(3);
  });

  fireEvent.pointerUp(shown, { pointerId: 3, clientX: 65, clientY: 100 });
  // ピアノロールを開いたときの 1 つだけ。古い位置 (D2、1.5 拍目) を、新しい revision に送っていない。
  expect(requests()).toHaveLength(1);
});

test("once the capture is lost the drag is over: a pointerup from another pointer commits nothing", async () => {
  const held = await grab();
  fireEvent.lostPointerCapture(held, { pointerId: 3 });
  const back = await screen.findByRole("button", { name: /^D2 1 拍目のノート/u });
  expect(back.className).toBe("note chosen");
  fireEvent.pointerUp(back, { pointerId: 7, clientX: 65, clientY: 100 });
  expect(requests()).toHaveLength(1);
});

test("only the pointer that started the drag moves and ends it", async () => {
  const held = await grab();
  // 別のポインター (2 本めの指) は、ドラッグを動かさず、確定もしない。
  fireEvent.pointerMove(held, { pointerId: 7, clientX: 305, clientY: 100 });
  fireEvent.pointerUp(held, { pointerId: 7, clientX: 305, clientY: 100 });
  expect(requests()).toHaveLength(1);
  expect(held.className).toBe("note chosen dragging");

  fireEvent.pointerUp(held, { pointerId: 3, clientX: 65, clientY: 100 });
  expect(requests()).toHaveLength(2);
  expect(requests().at(-1)).toMatchObject({ command: { type: "note_move", note: { id: 100 }, pitch: 50, start: 1.5 } });
});
