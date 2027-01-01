// 曲の途中のテンポの変化: 置く、数を変える、旗を引く、位置を打つ、消す。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { tempoChangesOf } from "../logic/songTempo";
import type { Command, Project } from "../types";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { view } from "./fixtures";
import { ruler } from "./songScreens";
import { paced, press, tempoFlag } from "./songSignature";

vi.mock(import("../api"));

/** アプリの代わり: 変化を置く・移す・消す。 */
function changed(now: Project, command: Command): Project {
  const all = tempoChangesOf(now);
  const put = (from: unknown, at: number, bpm: number) => ({
    ...now,
    tempos: [...all.filter((one) => one.at !== from), { at, bpm }].toSorted((a, b) => a.at - b.at),
  });
  if (command.type === "tempo_change_set" && typeof command.at === "number")
    return put(command.at, command.at, command.bpm);
  if (command.type === "tempo_change_remove") return { ...now, tempos: all.filter((one) => one.at !== command.at) };
  if (command.type !== "tempo_change_move") return now;
  const moved = all.find((one) => one.at === command.from);
  return moved === undefined ? now : put(moved.at, typeof command.to === "number" ? command.to : 16, moved.bpm);
}
function open(start: Project, beats = 0) {
  serve(view({ project: start, playhead: { ...view().playhead, beats } }));
  answering((request, now) =>
    request.op === "dispatch" ? { project: changed(now.project, request.command), revision: now.revision + 1 } : {},
  );
  return renderApp();
}
const sent = (): Command[] => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const panel = () => screen.queryByRole("region", { name: "テンポの変化の設定" });
const field = (name: string) => screen.getByRole<HTMLInputElement>("textbox", { name });
const ADD = "再生位置の小節からテンポを変える";

test("the button puts the tempo that holds there, and the tempo can be typed at once", async () => {
  const user = await open(paced(), 9);
  await press("Song");
  expect(document.querySelector(".song-ruler.halved")).toBeNull();
  await user.click(screen.getByRole("button", { name: ADD }));
  await settled();
  expect(document.activeElement).toBe(field("ここからのテンポ"));
  await user.keyboard("92.5{Enter}");
  await user.click(screen.getByRole("button", { name: "ここからのテンポを上げる" }));
  await settled();
  const set = { type: "tempo_change_set", at: 8 };
  expect(sent()).toEqual([
    { ...set, bpm: 120 },
    { ...set, bpm: 92.5 },
    { ...set, bpm: 93.5 },
  ]);
  expect([tempoFlag().textContent, document.querySelector(".song-ruler.halved") !== null]).toEqual(["93.5", true]);
  // もうあるところでは、開くだけ。
  await user.click(screen.getByRole("button", { name: "欄を閉じる" }));
  await user.click(screen.getByRole("button", { name: ADD }));
  expect(panel()).not.toBeNull();
  expect(sent()).toHaveLength(3);
});

test("a flag is opened by a press, and a pull sends one command, only when it is let go", async () => {
  await open(paced([8, 90]));
  await press("Song");
  ruler();
  down(tempoFlag(), 200);
  up(tempoFlag(), 200);
  await settled();
  expect(panel()).not.toBeNull();
  down(tempoFlag(), 200);
  for (const x of [240, 300, 400]) move(tempoFlag(), x);
  // 離す前に、行き先を見せる。
  expect(tempoFlag().getAttribute("aria-label")).toBe("5:1:000 から 90 BPM");
  expect(sent()).toEqual([]);
  up(tempoFlag(), 400);
  await settled();
  expect(sent()).toEqual([{ type: "tempo_change_move", from: 8, to: 16 }]);
  // 欄は、移った変化に付いていく。
  expect(field("テンポの変わる位置").value).toBe("5:1:000");
});

test("a pull ends and sends nothing when somebody else changes the tempos", async () => {
  await open(paced([8, 90]));
  await press("Song");
  ruler();
  down(tempoFlag(), 200);
  move(tempoFlag(), 300);
  external({ project: paced([8, 91]) }, { op: "show" });
  await settled();
  move(tempoFlag(), 300);
  up(tempoFlag(), 300);
  await settled();
  expect(sent()).toEqual([]);
  expect(tempoFlag().textContent).toBe("91");
});

test("everything is done from the keyboard, and Escape goes back to the flag", async () => {
  const user = await open(paced([8, 90]));
  await press("Song");
  tempoFlag().focus();
  await user.keyboard("{Enter}");
  expect(document.activeElement).toBe(panel());
  await user.keyboard("{Escape}");
  expect([panel(), document.activeElement]).toEqual([null, tempoFlag()]);
  await user.keyboard("{Enter}");
  await user.clear(field("テンポの変わる位置"));
  await user.type(field("テンポの変わる位置"), "5:1{Enter}");
  await settled();
  await user.click(screen.getByRole("button", { name: "消す" }));
  await settled();
  expect(sent()).toEqual([
    { type: "tempo_change_move", from: 8, to: { bar: 5, beat: 1, tick: 0 } },
    { type: "tempo_change_remove", at: 16 },
  ]);
  expect(panel()).toBeNull();
  expect(document.activeElement).not.toBe(document.body);
});

const bar = () => document.querySelector(".tempo")?.textContent;
test("the top bar says whose tempo it shows, and the one at the playhead when that is another", async () => {
  await open(paced([8, 92.5]), 9);
  expect(bar()).toBe("−曲の頭120.00BPM＋いま 92.5");
  external({ playhead: { ...view().playhead, beats: 4 } }, { op: "show" });
  await settled();
  expect(bar()).toBe("−曲の頭120.00BPM＋");
  external({ project: paced() }, { op: "show" });
  await settled();
  expect(bar()).toBe("−120.00BPM＋");
});
