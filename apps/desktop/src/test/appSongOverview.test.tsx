// 曲の全体の帯: 枠が、見ている範囲を表し、引けば替わる。画面だけのことなので、何も送らない。再生しているあいだは、線だけが動く。
import { act, fireEvent, screen } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { outlineOf } from "../logic/songOverview";
import { external } from "./appHarness";
import { down, move, up } from "./chainHarness";
import { playhead, playing } from "./fixtures";
import { lowWindow } from "./lowWindow";
import { focusSong, openSong, sent } from "./songEditor";
import { frame, headLeft, isWhole, LONGER, overview, sightSaid, SONG } from "./overviewScreen";

vi.mock(import("../api"));
vi.mock(import("../logic/songOverview"), { spy: true });

const WHOLE = ["0px", "800px"];

beforeEach(() => {
  vi.mocked(outlineOf).mockClear();
});

afterEach(() => {
  vi.useRealTimers();
});

/** 真ん中の 32 拍 (200 px から 400 px の幅) を見ているところ。 */
async function zoomed() {
  const user = await openSong(SONG);
  await user.click(screen.getByRole("button", { name: "曲を拡大" }));
  return user;
}

test("the frame is the whole strip until the song is zoomed, and follows every way of moving", async () => {
  const user = await openSong(SONG);
  expect([isWhole(), frame()]).toEqual([true, WHOLE]);
  await user.click(screen.getByRole("button", { name: "曲を拡大" }));
  expect([isWhole(), frame()]).toEqual([false, ["200px", "400px"]]);
  await user.click(screen.getByRole("button", { name: /^全体/u }));
  expect([isWhole(), frame()]).toEqual([true, WHOLE]);
});

test("the frame is pulled across, zoomed down and up, and by its ends; nothing is sent", async () => {
  await zoomed();
  const strip = overview();
  const pull = (from: number, across: number, lower = 0) => {
    down(strip, from);
    move(strip, from + across, lower);
    const now = frame();
    up(strip, from + across, lower);
    expect(frame(), "離しても、動かない").toEqual(now);
    return now;
  };
  expect(pull(400, 100)).toEqual(["300px", "400px"]);
  expect(pull(400, -900)).toEqual(["0px", "400px"]);
  expect(pull(200, 0, 66)).toEqual(["100px", "200px"]);
  expect(pull(200, 0, -66)).toEqual(["0px", "400px"]);
  expect(pull(400, 100)).toEqual(["0px", "500px"]);
  expect(pull(0, 100)).toEqual(["100px", "400px"]);
  expect(sent()).toEqual([]);
});

test("every move counts from the press: over the edge, zoomed, and back, it is the same sight again", async () => {
  await zoomed();
  const strip = overview();
  down(strip, 300);
  move(strip, 400);
  expect(frame()).toEqual(["300px", "400px"]);
  move(strip, -900, 200);
  move(strip, 350);
  expect(frame()).toEqual(["250px", "400px"]);
  move(strip, 300);
  expect(frame()).toEqual(["200px", "400px"]);
  up(strip, 300);
});

test("a press outside brings that place into the middle, and can be pulled on", async () => {
  await zoomed();
  const strip = overview();
  down(strip, 700);
  expect(frame()).toEqual(["400px", "400px"]);
  move(strip, 600);
  expect(frame()).toEqual(["300px", "400px"]);
  up(strip, 600);
  expect(sent()).toEqual([]);
});

test("Escape puts the sight back to what it was before the press, and only the first button pulls", async () => {
  await zoomed();
  const strip = overview();
  for (const x of [400, 700]) {
    down(strip, x);
    move(strip, x - 90, 80);
    expect(frame()).not.toEqual(["200px", "400px"]);
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(frame()).toEqual(["200px", "400px"]);
    move(strip, 10);
    up(strip, 10);
    expect(frame()).toEqual(["200px", "400px"]);
  }
  down(strip, 700, 0, { button: 2 });
  expect(frame()).toEqual(["200px", "400px"]);
});

test("the keys move by half a view and say the bars; the wheel and the hand say nothing", async () => {
  const user = await zoomed();
  focusSong();
  await user.keyboard("{PageDown}");
  expect([frame(), sightSaid()]).toEqual([["400px", "400px"], "小節 9〜16 / 全 16 小節"]);
  await user.keyboard("{PageUp}{PageUp}{PageUp}");
  expect([frame(), sightSaid()]).toEqual([["0px", "400px"], "小節 1〜8 / 全 16 小節"]);
  down(overview(), 100);
  move(overview(), 200);
  expect(sightSaid()).toBe("");
  up(overview(), 200);
  await user.keyboard("0");
  expect([isWhole(), sightSaid()]).toEqual([true, "小節 1〜16 / 全 16 小節"]);
  expect(sent()).toEqual([]);
});

/** 曲が、`loopEnd` 拍まで伸びた。 */
const grow = (revision: number, loopEnd: number) => {
  const loop = { enabled: true, start: 0, end: loopEnd };
  act(() => {
    external({ revision, project: { ...SONG, transport: { ...SONG.transport, loop } } }, { op: "show" });
  });
};

test.each([
  ["the key", (user: UserEvent) => user.keyboard("0")],
  ["the button", (user: UserEvent) => user.click(screen.getByRole("button", { name: /^全体/u }))],
])("after the whole by %s, a song that grows is still seen whole; a part stays the part", async (_, toWhole) => {
  const user = await zoomed();
  grow(1, 128);
  expect([isWhole(), frame()]).toEqual([false, ["100px", "200px"]]);
  focusSong();
  await toWhole(user);
  grow(2, 256);
  expect([isWhole(), frame()]).toEqual([true, WHOLE]);
});

test("the strip is for the eye and the hand only: no stop for Tab, nothing to be read", async () => {
  await openSong(SONG);
  const strip = overview();
  expect(strip.closest("[aria-hidden=true]")).not.toBeNull();
  expect(strip.parentElement?.querySelectorAll("[tabindex], button, input")).toHaveLength(0);
});

test("a low window leaves the room to the rows, and the keys still move", async () => {
  lowWindow.set(true);
  const user = await zoomed();
  expect(document.querySelector(".song-overview")).toBeNull();
  focusSong();
  await user.keyboard("{PageDown}");
  expect(sightSaid()).toBe("小節 9〜16 / 全 16 小節");
});

test("while the song plays only the line moves: the drawing is not made again, and no key is told", async () => {
  // 描画の時刻と performance.now() を、同じ時計にする (jsdom では、始まりが違う)。
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance"] });
  const user = await zoomed();
  act(() => {
    external(
      { ...playing(10, 1), playhead: playhead({ beats: 4, rolling: true, at_ms: 20 }), project: SONG },
      { op: "show" },
    );
  });
  const made = vi.mocked(outlineOf).mock.calls.length;
  const before = headLeft();
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  // 120 BPM の 1 秒は 2 拍。
  expect([before, headLeft()]).toEqual(["50px", "75px"]);
  focusSong();
  await user.keyboard("{PageDown}");
  expect([frame(), sightSaid()]).toEqual([["400px", "400px"], ""]);
  expect(vi.mocked(outlineOf).mock.calls).toHaveLength(made);
});

test("an answer that changes no placement draws nothing; one that does draws once", async () => {
  await openSong(SONG);
  const made = vi.mocked(outlineOf).mock.calls.length;
  act(() => {
    external({ revision: 1, project: structuredClone(SONG) }, { op: "show" });
  });
  expect(vi.mocked(outlineOf).mock.calls).toHaveLength(made);
  act(() => {
    external({ revision: 2, project: LONGER }, { op: "show" });
  });
  expect(vi.mocked(outlineOf).mock.calls).toHaveLength(made + 1);
});
