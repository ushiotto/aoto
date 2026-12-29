// 曲の画面の下の、線の欄: だれが下の欄を持つか、どの線を見せるか、フォーカスがどこへ行くか、手の動き 1 つが依頼 1 つか。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { yOf } from "../logic/laneDrawing";
import { external, requests } from "./appHarness";
import { settled } from "./chainHarness";
import { playhead } from "./fixtures";
import { at, CUTOFF, laneFor, VOLUME } from "./laneFixtures";
import { inPanel, measured, openLine, openSong, panel, picked, plot, pressRow, pull, song } from "./songLineHarness";
import { lined } from "./songLineRole";

vi.mock(import("../api"));

const LINE = { target: VOLUME, points: [at(0, -12), at(8, 0), at(16, -6)] };
const { scale } = laneFor(VOLUME);
/** 値 `db` の、絵の中での高さ (px)。 */
const y = (db: number) => yOf(scale.heightOf(db));
/** 送った Command。見るだけの依頼は、入らない。 */
const commands = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const roll = () => document.querySelector<HTMLElement>(".roll-place");
const rollShown = () => roll() !== null;
const reading = () => inPanel().getAllByRole("status")[0]?.textContent;
const why = () => inPanel().getAllByRole("status").at(-1)?.textContent;
const button = () => screen.getByRole("button", { name: "曲の線の欄" });

test("A puts the line in the place of the clip and takes the focus there, and A again gives both back", async () => {
  const user = await openSong(lined([LINE]));
  expect(panel()).toBeNull();
  await user.keyboard("a");
  await settled();
  expect(plot()).toBe(document.activeElement);
  expect(rollShown()).toBe(false);
  expect(button().getAttribute("aria-pressed")).toBe("true");
  expect(reading()).toBe("3 点");
  await user.keyboard("a");
  await settled();
  expect(panel()).toBeNull();
  expect(rollShown()).toBe(true);
  expect(song()).toBe(document.activeElement);
  // 見るだけ: 何も送らない。
  expect(commands()).toEqual([]);
});

test("Escape in the line goes to the song and leaves the line open, and the button opens and closes it", async () => {
  const user = await openLine();
  await user.keyboard("{Escape}");
  expect(song()).toBe(document.activeElement);
  expect(panel()).not.toBeNull();
  await user.click(button());
  expect(panel()).toBeNull();
  await user.click(button());
  await settled();
  expect(plot()).toBe(document.activeElement);
});

test("Enter and a double click open the clip in the place of the line, and A brings the same line back", async () => {
  const user = await openLine();
  await user.selectOptions(inPanel().getByRole("combobox", { name: "線の値" }), "track_mix/pan");
  // 1 回押すだけなら、線の欄のまま、トラックがついてくる。
  const row = await pressRow("Lead", 300);
  expect(picked("線のトラック")).toBe("Lead");
  expect(picked("線の値")).toMatch(/音量$/u);
  fireEvent.doubleClick(row);
  await settled();
  expect(panel()).toBeNull();
  expect(roll()?.contains(document.activeElement)).toBe(true);
  expect(roll()?.querySelector("strong")?.textContent).toBe("Lead › Solo");
  act(() => {
    song().focus();
  });
  await user.keyboard("a");
  await pressRow("Bass", 100);
  expect([picked("線のトラック"), picked("線の値")]).toEqual(["Bass", "パン"]);
  act(() => {
    song().focus();
  });
  await user.keyboard("{Enter}");
  await settled();
  expect(panel()).toBeNull();
  expect(roll()?.contains(document.activeElement)).toBe(true);
});

const clipLane = () => screen.getByRole("region", { name: /のエンベロープ$/u });
const inClipLane = () => {
  act(() => {
    within(clipLane()).getByRole("listbox").focus();
  });
};

test("A in the lane of a clip opens the line on the song page, and does nothing on the session page", async () => {
  const user = await openSong(lined([LINE]));
  await pressRow("Lead", 300);
  await user.selectOptions(screen.getByRole("combobox", { name: "エンベロープ" }), "track_mix/pan");
  inClipLane();
  await user.keyboard("a");
  await settled();
  expect(plot()).toBe(document.activeElement);
  expect(rollShown()).toBe(false);
  await user.keyboard("a");
  expect(song()).toBe(document.activeElement);
  await user.click(screen.getByRole("button", { name: "Session" }));
  inClipLane();
  await user.keyboard("a");
  expect(clipLane().contains(document.activeElement)).toBe(true);
  await user.click(screen.getByRole("button", { name: "Song" }));
  await settled();
  expect(panel()).toBeNull();
});

test("a return has no row, but its line opens from the list", async () => {
  const user = await openLine();
  await user.selectOptions(inPanel().getByRole("combobox", { name: "線のトラック" }), "20");
  expect(picked("線の値")).toMatch(/音量$/u);
  measured();
  await pull([100, y(0)], [100, y(0)]);
  expect(commands()).toMatchObject([{ type: "envelope_set_point", scene: "song", track: { id: 20 } }]);
});

test("the line says when it is not what moves the value now", async () => {
  await openLine(lined([LINE]));
  expect(why()).toBe("");
  act(() => {
    const sources = [{ track: 10, source: "session" as const, next: null, target: null }];
    external({ playhead: playhead({ sources }) }, { op: "show" });
  });
  await settled();
  expect(why()).toMatch(/^曲から離れています/u);
});

test("without a line the panel says that lines stay with the time", async () => {
  await openLine();
  inPanel().getByText("曲の時間の線。配置を動かしても、線は動きません");
  expect(document.querySelectorAll(".song-line-band")).toHaveLength(2);
});

test("a line that cannot be read says why, and takes the focus to its points when they come", async () => {
  const user = await openSong(lined([LINE]));
  vi.mocked(api.readLine).mockResolvedValueOnce({ ok: false, refusal: { kind: "rejected", message: "no answer" } });
  vi.useFakeTimers({ shouldAdvanceTime: true });
  await user.keyboard("a");
  await act(() => vi.advanceTimersByTimeAsync(1));
  inPanel().getByText(/^線の点を読めません。読み直しています: .*no answer/u);
  expect(panel()).toBe(document.activeElement);
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(plot()).toBe(document.activeElement);
  expect(reading()).toBe("3 点");
  vi.useRealTimers();
});

test("a value whose device is gone gives way to the volume, and comes back with it", async () => {
  const whole = lined([LINE, { target: CUTOFF, points: [at(0, 500)] }]);
  const user = await openLine(whole);
  await user.selectOptions(inPanel().getByRole("combobox", { name: "線の値" }), "device_param/id:1004/cutoff_hz");
  await settled();
  expect(reading()).toBe("1 点");
  const tracks = lined([LINE]).tracks.map((own) =>
    Object.assign({}, own, { devices: own.devices.filter(({ kind }) => kind !== "filter") }),
  );
  const gone = { ...whole, tracks };
  act(() => {
    external({ project: gone, revision: 1 }, { op: "show" });
  });
  await settled();
  expect(picked("線の値")).toMatch(/音量$/u);
  expect(reading()).toBe("3 点");
  act(() => {
    external({ project: whole, revision: 2 }, { op: "show" });
  });
  await settled();
  expect(picked("線の値")).toMatch(/Cutoff/u);
});

test("the lane of the session page is not touched by an open line of the song", async () => {
  const user = await openLine();
  await user.click(screen.getByRole("button", { name: "Session" }));
  expect(panel()).toBeNull();
  expect(rollShown()).toBe(true);
  await user.click(screen.getByRole("button", { name: "Song" }));
  expect(panel()).not.toBeNull();
});
