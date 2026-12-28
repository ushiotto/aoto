// 曲の画面から送るもの: 目盛りを押す (頭出し)・引く (ループの範囲)、キーでの頭出し、曲に戻すボタン。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Command, Playhead, View } from "../types";
import { answering, external, holdNextAnswer, renderApp, requests, serve } from "./appHarness";
import { down, move, POINTER, settled, up } from "./chainHarness";
import { project, track, transport, view } from "./fixtures";
import { ruler } from "./songScreens";

vi.mock(import("../api"));

const LOOP = transport({ loop: { enabled: false, start: 8, end: 16 } });
const SONG = project({ tracks: [track(), track({ id: 11, name: "Drums" })], transport: LOOP });
const at = (change: Partial<Playhead>): Partial<View> => ({ playhead: { ...view().playhead, ...change } });

/** 曲の画面を開く。目盛りは 1 小節 = 100 px。通った依頼は、位置とループに効く。 */
async function openSong(start: Partial<View> = {}) {
  serve({ ...view({ project: SONG }), ...start });
  answering((request, now) => {
    if (request.op !== "dispatch") return {};
    const { command } = request;
    if (command.type === "transport_seek" && typeof command.position === "number")
      return { playhead: { ...now.playhead, beats: command.position } };
    if (command.type !== "loop_set" || typeof command.start !== "number" || typeof command.end !== "number") return {};
    const loop = { ...now.project.transport.loop, start: command.start, end: command.end };
    return { project: { ...now.project, transport: { ...now.project.transport, loop } }, revision: now.revision + 1 };
  });
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Song" }));
  return user;
}
const sent = (): Command[] => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const seek = (position: number): Command => ({ type: "transport_seek", position });
/** 描いてあるループの範囲 (px)。目盛りの幅は、測れないあいだの 800 px。 */
const drawn = () => {
  const { left = "", width = "" } = document.querySelector<HTMLElement>(".song-loop")?.style ?? {};
  return [left, width];
};
/** 目盛りの番号。見ているところが動けば、変わる。 */
const seen = () => Array.from(document.querySelectorAll(".song-ruler > *"), (mark) => mark.textContent).join("|");
const focusSong = () => {
  act(() => {
    screen.getByRole("main", { name: "曲" }).focus();
  });
};

test("a press on the ruler seeks, once, and sends nothing else while a launched clip plays", async () => {
  await openSong(at({ sources: [{ track: 10, source: "session", next: null, target: null }] }));
  down(ruler(), 290);
  up(ruler(), 291);
  await settled();
  expect(sent()).toEqual([seek(12)]);
  expect(screen.getByText(/aoto --live transport-seek 12/u)).toBeDefined();
});

test("a pull sets the range on release, draws it until then, and does not switch the loop on", async () => {
  await openSong();
  expect(drawn()).toEqual(["200px", "200px"]);
  down(ruler(), 510);
  move(ruler(), 690);
  expect(drawn()).toEqual(["500px", "200px"]);
  expect(sent()).toEqual([]);
  const answer = holdNextAnswer();
  up(ruler(), 690);
  await settled();
  // 答えが来るまで、離した姿のまま。
  expect(drawn()).toEqual(["500px", "200px"]);
  expect(document.querySelector(".song-loop.on")).toBeNull();
  await act(async () => {
    answer();
    await settled();
  });
  expect(drawn()).toEqual(["500px", "200px"]);
  expect(sent()).toEqual([{ type: "loop_set", start: 20, end: 28 }]);
});

test("with Command, a press and a pull go by the beat", async () => {
  await openSong();
  // 1 拍 = 25 px。
  down(ruler(), 130);
  up(ruler(), 130, 0, { metaKey: true });
  down(ruler(), 526);
  move(ruler(), 600, 0, { metaKey: true });
  up(ruler(), 676, 0, { metaKey: true });
  await settled();
  expect(sent()).toEqual([seek(5), { type: "loop_set", start: 21, end: 27 }]);
});

test("another button of the mouse does nothing, and a range pulled back to itself sends nothing", async () => {
  await openSong();
  down(ruler(), 290, 0, { button: 2 });
  up(ruler(), 290, 0, { button: 2 });
  down(ruler(), 400);
  move(ruler(), 600);
  up(ruler(), 402);
  await settled();
  expect(sent()).toEqual([]);
});

test("an end of the range is moved alone", async () => {
  await openSong();
  down(ruler(), 401);
  move(ruler(), 600);
  up(ruler(), 600);
  await settled();
  expect(sent()).toEqual([{ type: "loop_set", start: 8, end: 24 }]);
});

test.each<[string, () => void]>([
  ["Escape", () => void fireEvent.keyDown(document.body, { key: "Escape" })],
  ["a lost pointer", () => void fireEvent.pointerCancel(ruler(), POINTER)],
  ["the window going behind", () => void fireEvent.blur(window)],
  ["the other page", () => void fireEvent.click(screen.getByRole("button", { name: "Session" }))],
])("a pull ended by %s sends nothing", async (_, end) => {
  await openSong();
  down(ruler(), 510);
  move(ruler(), 690);
  act(end);
  for (const left of screen.queryAllByTitle(/^押すと、再生位置を移す/u)) up(left, 690);
  await settled();
  expect(sent()).toEqual([]);
  expect(document.querySelector(".pulling")).toBeNull();
});

test("the keys go line by line, also while the answers are still to come", async () => {
  const user = await openSong(at({ beats: 5 }));
  focusSong();
  const first = holdNextAnswer();
  await user.keyboard("..");
  await act(async () => {
    first();
    await settled();
  });
  await user.keyboard(",");
  await settled();
  expect(sent()).toEqual([seek(8), seek(12), seek(8)]);
});

test("after a key has gone to a line, the next key counts from where the song is by then", async () => {
  const user = await openSong(at({ beats: 5 }));
  focusSong();
  await user.keyboard(".");
  await settled();
  act(() => {
    external(at({ beats: 21 }), { op: "show" });
  });
  await user.keyboard(".");
  await settled();
  expect(sent()).toEqual([seek(8), seek(24)]);
});

test("a line reached by the keys comes into view", async () => {
  const user = await openSong();
  focusSong();
  await user.keyboard("+++");
  const before = seen();
  await user.keyboard(",");
  await settled();
  expect(sent()).toEqual([seek(0)]);
  expect(seen()).not.toBe(before);
});

test("Option+Enter on a return button does not wait; a track about to leave has the button too", async () => {
  const user = await openSong(at({ sources: [{ track: 11, source: "song", next: "session", target: 16 }] }));
  act(() => {
    screen.getByRole("button", { name: "Drums を曲に戻す" }).focus();
  });
  await user.keyboard("{Alt>}{Enter}{/Alt}");
  await settled();
  expect(sent()).toEqual([{ type: "arrange_return", track: { id: 11 }, now: true }]);
});

test("a track away returns at the next boundary, at once with Option, and so do all of them", async () => {
  await openSong(at({ sources: [{ track: 11, source: "stopped", next: null, target: null }] }));
  expect(screen.queryByRole("button", { name: "Bass を曲に戻す" })).toBeNull();
  const own = screen.getByRole("button", { name: "Drums を曲に戻す" });
  fireEvent.click(own);
  fireEvent.click(own, { altKey: true });
  fireEvent.click(screen.getByRole("button", { name: "すべてのトラックを曲に戻す" }));
  await settled();
  expect(sent()).toEqual([
    { type: "arrange_return", track: { id: 11 }, now: false },
    { type: "arrange_return", track: { id: 11 }, now: true },
    { type: "arrange_return", track: null, now: false },
  ]);
});

test("with every track in the song there is nothing to return", async () => {
  await openSong();
  const all = screen.getByRole("button", { name: "すべてのトラックを曲に戻す" });
  expect(all.hasAttribute("disabled")).toBe(true);
  expect(all.title).toBe("どのトラックも、曲から離れていない");
});

test.each(["Drums を曲に戻す", "すべてのトラックを曲に戻す"])(
  "when '%s' can no longer be pressed, the focus goes to the song and its keys go on working",
  async (name) => {
    const user = await openSong(at({ sources: [{ track: 11, source: "stopped", next: null, target: null }] }));
    act(() => {
      screen.getByRole("button", { name }).focus();
    });
    // 境界で、アプリがトラックを曲に戻した。
    act(() => {
      external(at({ sources: [] }), { op: "show" });
    });
    await settled();
    expect(document.activeElement).toBe(screen.getByRole("main", { name: "曲" }));
    await user.keyboard(".");
    await settled();
    expect(sent()).toEqual([seek(4)]);
  },
);

test("the key for the next line stops at the end of the song", async () => {
  const user = await openSong(at({ beats: 27 }));
  focusSong();
  // 曲は 8 小節 = 32 拍。
  await user.keyboard("....");
  await settled();
  expect(sent()).toEqual([seek(28), seek(32)]);
});
