// リターン・グループ・センドの画面: 足す、行き先を見せる、出力を選ぶ、センドの量・Pre・足す・消す。
import { screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Meter } from "../types";
import { live, requests, sent, tellMeters } from "./appHarness";
import { down, move, up } from "./chainHarness";
import { project, track, view } from "./fixtures";
import { face, level, openRouting, openSession, route } from "./routingHarness";

vi.mock(import("../api"));

const TO_ROOM = "Bass から 03 Room へのセンド";
const TO_HALL = "Bass から 04 Hall へのセンド";
const button = (name: string) => screen.getByRole("button", { name });
const options = (select: HTMLElement) =>
  within(select)
    .getAllByRole<HTMLOptionElement>("option")
    .map(({ text, disabled }) => (disabled ? `[${text}]` : text));

const listed = (name: string) =>
  within(screen.getByRole("list", { name }))
    .queryAllByRole("listitem")
    .map((item) => item.textContent);
const drag = (to: number) => {
  const knob = level(TO_ROOM);
  down(knob, 0);
  move(knob, to / 2);
  move(knob, to);
  up(knob, to);
};
const pre = () => face().getByRole("button", { name: `${TO_ROOM}を、ストリップの前から送る` });
/** 送った依頼の、つまみの合言葉。古い順。 */
const gestures = () => requests().map((request) => ("gesture" in request ? request.gesture : undefined));

test("a return and a group are added as what they are, and appear in the session", async () => {
  const user = await openSession({ project: project() });
  // リターンもグループもなければ、行き先の行は出ない。
  expect(screen.queryByRole("button", { name: /の行き先:/u })).toBeNull();
  await user.click(button("+ Return"));
  expect(sent()).toEqual({ type: "return_add", name: "Return 1" });
  expect(await screen.findByText(live("return-add 'Return 1'"))).toBeDefined();
  expect(route("Return 1")).toBeDefined();
  await user.click(button("+ Group"));
  expect(sent()).toEqual({ type: "group_add", name: "Group 1" });
});

test("every column says where its sound goes: the depth, the next group, the whole way, and how many sends", async () => {
  await openSession();
  expect(route("Bass").textContent).toBe("→ 05 DrumsS1");
  expect(route("Bass").getAttribute("aria-label")).toBe("Bass の行き先: 05 Drums → 06 Mix → Master、センド 1");
  expect(route("Bass").title).toContain("グループ 2 段の中");
  expect(route("Lead").textContent).toBe("→ Master");
  expect(listed("Mix の中身")).toEqual(["05 Drums", "01 Bass"]);
  expect(listed("Room の送り元")).toEqual(["01 Bass -6 dB"]);
  expect(listed("Hall の送り元")).toEqual([]);
});

test("the row opens the routing, FX the devices, in the same place; pressing again closes it", async () => {
  const user = await openRouting();
  expect(route("Bass").getAttribute("aria-pressed")).toBe("true");
  await user.click(button("デバイスチェーンの面"));
  expect(screen.getByRole("region", { name: "デバイスチェーン" })).toBeDefined();
  expect(route("Bass").getAttribute("aria-pressed")).toBe("false");
  await user.click(button("行き先の面"));
  // 別のトラックを選んでも、面は同じ。
  await user.dblClick(button("Lead シーン1 空"));
  expect(face().getByText("Lead")).toBeDefined();
  await user.click(route("Lead"));
  expect(screen.queryByRole("region", { name: "行き先" })).toBeNull();
});

test("an output is chosen; what is refused is there, disabled, with the reason", async () => {
  const user = await openRouting("Drums", {
    refused_routes: [
      {
        track: 30,
        outputs: [{ reason: "it would loop", why: { name: "routing", of: { name: "loop", of: 30 } }, to: [30] }],
        sends: [],
      },
    ],
  });
  const output = face().getByRole("combobox", { name: "Drums の出力" });
  expect(options(output)).toEqual([
    "Master",
    expect.stringMatching(/^\[05 Drums — 「Drums」の音が、自分に戻ってきます/u),
    "06 Mix",
  ]);
  await user.selectOptions(output, "Master");
  expect(sent()).toEqual({ type: "track_set_output", track: { id: 30 }, group: null });
  await user.selectOptions(face().getByRole("combobox", { name: "Drums の出力" }), "06 Mix");
  expect(sent()).toEqual({ type: "track_set_output", track: { id: 30 }, group: { id: 31 } });
  expect(await screen.findByText(live("track-set-output id:30 id:31", 1))).toBeDefined();
});

test("a send is added to a return that has none yet; a loop is there, disabled, with the reason", async () => {
  const user = await openRouting("Bass", {
    refused_routes: [
      {
        track: 10,
        outputs: [],
        sends: [{ reason: "it would loop", why: { name: "routing", of: { name: "loop", of: 10 } }, to: [21] }],
      },
    ],
  });
  expect(options(face().getByRole("combobox", { name: "センドを足す" }))).toEqual([
    "＋ センドを足す",
    expect.stringMatching(/^\[04 Hall — 「Bass」の音が、自分に戻ってきます/u),
  ]);
  await user.click(route("Lead"));
  await user.selectOptions(face().getByRole("combobox", { name: "センドを足す" }), "04 Hall");
  expect(sent()).toEqual({ type: "send_set", track: { id: 11 }, to: { id: 21 }, level_db: 0 });
  await waitFor(() => {
    expect(level("Lead から 04 Hall へのセンド").getAttribute("aria-valuetext")).toBe("0 dB");
  });
});

test("one drag of a send is one gesture, and the next drag another", async () => {
  await openRouting();
  drag(-40);
  await waitFor(() => {
    expect(level(TO_ROOM).getAttribute("aria-valuetext")).toBe("-21.2 dB");
  });
  const first = gestures();
  expect(first.length).toBeGreaterThan(0);
  expect(new Set(first).size).toBe(1);
  expect(first[0]).toEqual(expect.any(String));
  drag(20);
  await waitFor(() => {
    expect(new Set(gestures()).size).toBe(2);
  });
  expect(sent()).toMatchObject({ type: "send_set", track: { id: 10 }, to: { id: 20 } });
});

test("a send is stepped, typed and reset from the keyboard, like any other dial", async () => {
  const user = await openRouting();
  level(TO_ROOM).focus();
  await user.keyboard("{ArrowUp}");
  expect(sent()).toMatchObject({ type: "send_set", level_db: -5 });
  await user.keyboard("{Shift>}{ArrowDown}{/Shift}");
  expect(sent()).toMatchObject({ level_db: -5.1 });
  await user.keyboard("{Enter}");
  await user.keyboard("-12{Enter}");
  expect(sent()).toEqual({ type: "send_set", track: { id: 10 }, to: { id: 20 }, level_db: -12 });
  expect(document.activeElement).toBe(level(TO_ROOM));
  await user.keyboard("{Delete}");
  expect(sent()).toMatchObject({ level_db: 0 });
});

test("pre turns over, and says which it is", async () => {
  const user = await openRouting();
  expect(pre().textContent).toBe("Post");
  await user.click(pre());
  expect(sent()).toEqual({ type: "send_set_pre", track: { id: 10 }, to: { id: 20 }, pre: true });
  await waitFor(() => {
    expect(pre().textContent).toBe("Pre");
  });
  expect(pre().getAttribute("aria-pressed")).toBe("true");
});

test("removing a send hands the focus to the next one, and to the list to add from after the last", async () => {
  const user = await openRouting();
  await user.selectOptions(face().getByRole("combobox", { name: "センドを足す" }), "04 Hall");
  await waitFor(() => {
    expect(level(TO_HALL)).toBeDefined();
  });
  await user.click(face().getByRole("button", { name: `${TO_ROOM}を消す` }));
  expect(sent()).toEqual({ type: "send_remove", track: { id: 10 }, to: { id: 20 } });
  await waitFor(() => {
    expect(face().queryByRole("slider", { name: TO_ROOM })).toBeNull();
  });
  expect(document.activeElement).toBe(face().getByRole("button", { name: `${TO_HALL}を消す` }));
  await user.keyboard("{Enter}");
  await waitFor(() => {
    expect(face().queryAllByRole("slider")).toEqual([]);
  });
  expect(document.activeElement).toBe(face().getByRole("combobox", { name: "センドを足す" }));
});

test("a project with nowhere else to go says how to make a return", async () => {
  const user = await openSession(view({ project: project({ tracks: [track()] }) }));
  await user.click(button("Bass のデバイスチェーン"));
  await user.click(button("行き先の面"));
  expect(options(face().getByRole("combobox", { name: "Bass の出力" }))).toEqual(["Master"]);
  expect(options(face().getByRole("combobox", { name: "センドを足す" }))).toEqual([
    "足せるリターンがない (+ Return で作る)",
  ]);
});

const meter = (samples_over_0db: number): Meter => ({
  peak_db: [2, 2],
  rms_db: [-9, -9],
  samples_over_0db,
  samples_not_finite: 0,
});

test("a return has its own count over 0 dB and its own chain, from the first place", async () => {
  const user = await openRouting("Room");
  await tellMeters({ tracks: [{ id: 20, meter: meter(7) }], master: meter(0), reductions: [] });
  expect(face().getByText("0 dB 超え 7").className).toContain("hot");
  await user.click(button("デバイスチェーンの面"));
  await user.selectOptions(screen.getByRole("combobox", { name: "デバイスを足す" }), "eq");
  expect(sent()).toEqual({ type: "device_insert", track: { id: 20 }, position: 1, kind: "eq" });
});
