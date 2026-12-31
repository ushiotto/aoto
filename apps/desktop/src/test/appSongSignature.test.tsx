// 曲の途中の拍子の変化: 置く、数を変える、旗を引く、位置を打つ、消す。
import { fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, renderApp, requests, serve } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { project, track, view } from "./fixtures";
import { press } from "./screenSteps";
import { change, changingSong, flag, openFlag } from "./songSignature";
import { ruler } from "./songScreens";
import { changesOf } from "../logic/songSignature";
import type { Command, Project } from "../types";

vi.mock(import("../api"));

/** アプリの代わり: 変化を置く・移す・消す。 */
function changed(now: Project, command: Command): Project {
  const others = (at: unknown) => changesOf(now).filter((one) => one.at !== at);
  const put = (at: number, numerator: number, denominator: number) =>
    [...others(at), change(at, numerator, denominator)].toSorted((a, b) => a.at - b.at);
  if (command.type === "signature_change_set" && typeof command.at === "number")
    return { ...now, signatures: put(command.at, command.numerator, command.denominator) };
  if (command.type === "signature_change_remove") return { ...now, signatures: others(command.at) };
  if (command.type === "signature_change_move") {
    const moved = changesOf(now).find((one) => one.at === command.from);
    const to = typeof command.to === "number" ? command.to : 16;
    return moved ? { ...now, signatures: [...others(command.from), { ...moved, at: to }] } : now;
  }
  return now;
}
function open(start: Project, beats = 0) {
  serve(view({ project: start, playhead: { ...view().playhead, beats } }));
  answering((request, now) =>
    request.op === "dispatch" ? { project: changed(now.project, request.command), revision: now.revision + 1 } : {},
  );
  return renderApp();
}
const sent = (): Command[] => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const panel = () => screen.queryByRole("region", { name: "拍子の変化の設定" });
const numbers = () => Array.from(document.querySelectorAll(".song-bar"), (one) => one.textContent);

test("the button puts a change at the bar of the playhead, and opens it to be changed", async () => {
  const user = await open(project({ tracks: [track()] }), 9);
  await press("Song");
  await user.click(screen.getByRole("button", { name: "再生位置の小節から拍子を変える" }));
  await settled();
  expect(panel()).not.toBeNull();
  await user.click(screen.getByRole("button", { name: "ここからの拍子の分子を下げる" }));
  await user.selectOptions(screen.getByRole("combobox", { name: "ここからの拍子の分母" }), "8");
  await settled();
  const set = { type: "signature_change_set", at: 8 };
  expect(sent()).toEqual([
    { ...set, numerator: 4, denominator: 4 },
    { ...set, numerator: 3, denominator: 4 },
    { ...set, numerator: 3, denominator: 8 },
  ]);
  expect(flag().textContent).toBe("3 3/8");
  // もうあるところでは、開くだけ。
  await user.click(screen.getByRole("button", { name: "欄を閉じる" }));
  await user.click(screen.getByRole("button", { name: "再生位置の小節から拍子を変える" }));
  expect(panel()).not.toBeNull();
  expect(sent()).toHaveLength(3);
});

test("the bars of the ruler start again at a change", async () => {
  await open(changingSong(change(8, 3)));
  await press("Song");
  // 3 小節めの番号は、旗が言う。重なる番号は、一部だけ見えないように、書かない。
  expect([numbers().slice(0, 4), flag().textContent]).toEqual([["1", "2", "", "4"], "3 3/4"]);
  // 2 小節めから 3 小節めまで (4/4) と、3 小節めから 4 小節めまで (3/4)。
  const [, second = 0, third = 0, fourth = 0] = Array.from(document.querySelectorAll<HTMLElement>(".song-bar"), (one) =>
    Number(one.style.left.replace("px", "")),
  );
  expect((fourth - third) / (third - second)).toBeCloseTo(3 / 4, 6);
});

test("a flag is opened by a press, and pulled to another bar with one command and no seek", async () => {
  await open(changingSong(change(8, 3)));
  await press("Song");
  ruler();
  down(flag(), 200);
  up(flag(), 200);
  await settled();
  expect(panel()).not.toBeNull();
  down(flag(), 200);
  move(flag(), 300);
  expect(document.querySelector(".song-ruler.pulling")).not.toBeNull();
  expect(sent()).toEqual([]);
  up(flag(), 300);
  await settled();
  expect(sent()).toEqual([{ type: "signature_change_move", from: 8, to: 12 }]);
  // 欄は、移った変化に付いていく。
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "拍子の変わる位置" }).value).toBe("4:1:000");
});

test("everything is done from the keyboard: open, type a place, remove, and Escape goes back to the flag", async () => {
  const user = await open(changingSong(change(8, 3)));
  await press("Song");
  flag().focus();
  await user.keyboard("{Enter}");
  expect(document.activeElement).toBe(panel());
  await user.keyboard("{Escape}");
  expect(panel()).toBeNull();
  expect(document.activeElement).toBe(flag());
  await user.keyboard("{Enter}");
  const place = screen.getByRole("textbox", { name: "拍子の変わる位置" });
  await user.clear(place);
  await user.type(place, "5:1{Enter}");
  await settled();
  await user.click(screen.getByRole("button", { name: "消す" }));
  await settled();
  expect(sent()).toEqual([
    { type: "signature_change_move", from: 8, to: { bar: 5, beat: 1, tick: 0 } },
    { type: "signature_change_remove", at: 16 },
  ]);
  expect(panel()).toBeNull();
  expect(document.activeElement).not.toBe(document.body);
});

test("the signature of the head says so, only in a song that changes", async () => {
  await open(changingSong(change(8, 3)));
  expect(screen.getByText("曲の頭")).toBeDefined();
  await openFlag();
  fireEvent.click(screen.getByRole("button", { name: "消す" }));
  await settled();
  expect(screen.queryByText("曲の頭")).toBeNull();
});
