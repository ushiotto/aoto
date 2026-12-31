// 音の行き先の画面で、答えを待つあいだに続けて操作したとき: 送るときの中身が、押したときに見ていたものと違えば、送らない。
import { act, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Command } from "../types";
import { external, holdNextAnswer, requests } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { bus, clip, project, track } from "./fixtures";
import { changing, face, level, openRouting, openSession, route, ROUTED, send } from "./routingHarness";

vi.mock(import("../api"));

const TO_ROOM = "Bass から 03 Room へのセンド";
const button = (name: string) => screen.getByRole("button", { name });
const commands = (): Command[] => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const types = () => commands().map(({ type }) => type);
/** Bass だけが入った Drums (マスターへ) と、Lead。 */
const BAND = changing(ROUTED, 30, { output: null });
/** 送ったものを Undo の 1 段にまとめる合言葉。 */
const gestures = () => requests().map((request) => ("gesture" in request ? request.gesture : undefined));
const question = () => within(screen.getByRole("alertdialog"));

test("a group that took in another track before the answer is not removed; the question is asked again", async () => {
  const user = await openRouting("Lead", { project: BAND });
  const deliver = holdNextAnswer();
  await user.selectOptions(face().getByRole("combobox", { name: "Lead の出力" }), "05 Drums");
  await user.click(button("Drums を消す"));
  expect(question().getByText("Remove with 1?")).toBeDefined();
  await user.click(question().getByRole("button", { name: "Yes" }));
  deliver();
  await settled();
  expect(types()).toEqual(["track_set_output"]);
  expect(question().getByText("Now with 2?")).toBeDefined();
  expect(document.activeElement).toBe(question().getByRole("button", { name: "No" }));
  await user.click(question().getByRole("button", { name: "Yes" }));
  expect(types()).toEqual(["track_set_output", "track_remove"]);
});

test("the members are compared one by one: the same number of others is asked about again", async () => {
  const user = await openRouting("Lead", { project: BAND });
  const deliver = holdNextAnswer();
  await user.selectOptions(face().getByRole("combobox", { name: "Lead の出力" }), "05 Drums");
  await user.click(route("Bass"));
  await user.selectOptions(face().getByRole("combobox", { name: "Bass の出力" }), "Master");
  await user.click(button("Drums を消す"));
  await user.click(question().getByRole("button", { name: "Yes" }));
  deliver();
  await settled();
  expect(types()).toEqual(["track_set_output", "track_set_output"]);
  expect(question().getByText("Now with 1?")).toBeDefined();
  expect(question().getByRole("button", { name: "Yes" }).title).toContain("Lead");
});

test("members that change while the question is open are asked about again, from No", async () => {
  const user = await openSession({ project: BAND });
  await user.click(button("Drums を消す"));
  question().getByRole("button", { name: "Yes" }).focus();
  act(() => {
    external(
      { project: changing(changing(BAND, 11, { output: 30 }), 10, { output: null }), revision: 1 },
      { op: "show" },
    );
  });
  expect(question().getByText("Now with 1?")).toBeDefined();
  expect(document.activeElement).toBe(question().getByRole("button", { name: "No" }));
  expect(requests()).toEqual([]);
});

test("a send that was removed does not come back when its dial is turned before the answer", async () => {
  const user = await openRouting();
  const deliver = holdNextAnswer();
  await user.click(face().getByRole("button", { name: `${TO_ROOM}を消す` }));
  const knob = level(TO_ROOM);
  down(knob, 100);
  move(knob, 70);
  up(knob, 70);
  deliver();
  await settled();
  expect(types()).toEqual(["send_remove"]);
  expect(face().queryByRole("slider", { name: TO_ROOM })).toBeNull();
});

test("a send that is back by the time it would be added keeps its level and its place before the strip", async () => {
  const sends = [send(20, -6), send(21, -40, true)];
  const user = await openRouting("Bass", { project: changing(ROUTED, 10, { sends }) });
  await user.click(face().getByRole("button", { name: "Bass から 04 Hall へのセンドを消す" }));
  await settled();
  const deliver = holdNextAnswer();
  await user.click(button("Undo"));
  await user.selectOptions(face().getByRole("combobox", { name: "センドを足す" }), "04 Hall");
  deliver();
  await settled();
  expect(types()).toEqual(["send_remove", "undo"]);
  expect(level("Bass から 04 Hall へのセンド").getAttribute("aria-valuetext")).toBe("-40 dB");
});

test("a track removed and brought back before it renumbers the rest, and the requests still name the same ones", async () => {
  const user = await openRouting("Bass");
  const deliver = holdNextAnswer();
  await user.click(button("Lead を消す"));
  await user.click(question().getByRole("button", { name: "Yes" }));
  await user.click(button("Undo"));
  await user.click(face().getByRole("button", { name: `${TO_ROOM}を消す` }));
  deliver();
  await settled();
  expect(commands()).toEqual([
    { type: "track_remove", track: { id: 11 } },
    { type: "undo" },
    { type: "send_remove", track: { id: 10 }, to: { id: 20 } },
  ]);
});

test("a second click on pre, before the answer, turns the same send back", async () => {
  const user = await openRouting("Bass", { project: changing(ROUTED, 10, { sends: [send(20), send(21, 0, true)] }) });
  const pre = face().getByRole("button", { name: "Bass から 04 Hall へのセンドを、ストリップの前から送る" });
  const deliver = holdNextAnswer();
  await user.click(pre);
  await user.click(pre);
  deliver();
  await settled();
  const to = { track: { id: 10 }, to: { id: 21 } };
  expect(commands()).toEqual([
    { type: "send_set_pre", ...to, pre: false },
    { type: "send_set_pre", ...to, pre: true },
  ]);
});

test("Escape puts a dragged send back where it was, in the same undo step", async () => {
  const user = await openRouting();
  const knob = level(TO_ROOM);
  down(knob, 100);
  move(knob, 60);
  await settled();
  await user.keyboard("{Escape}");
  await settled();
  expect(commands().at(-1)).toMatchObject({ type: "send_set", level_db: -6 });
  expect(commands()).toHaveLength(2);
  expect(new Set(gestures()).size).toBe(1);
  expect(gestures()).not.toContain(undefined);
  expect(level(TO_ROOM).getAttribute("aria-valuetext")).toBe("-6 dB");
});

/** I/O の「センドを足す」の、Hall の選択肢。 */
const hall = () =>
  within(face().getByRole("combobox", { name: "センドを足す" })).getByRole<HTMLOptionElement>("option", {
    name: /04 Hall/u,
  });

test("a send another client made the wrong way round is refused in the open panel, with the reason", async () => {
  await openRouting("Room");
  expect(hall().disabled).toBe(false);
  const refused_routes = [
    {
      track: 20,
      outputs: [],
      sends: [{ reason: "it would loop", why: { name: "routing", of: { name: "loop", of: 20 } } as const, to: [21] }],
    },
  ];
  act(() => {
    external({ project: changing(ROUTED, 21, { sends: [send(20)] }), refused_routes, revision: 1 }, { op: "show" });
  });
  expect(hall().disabled).toBe(true);
  expect(hall().text).toMatch(/^04 Hall — 「Room」の音が、自分に戻ってきます/u);
});

const MIXED = project({
  tracks: [
    track({ clips: [clip({ id: 50, name: "Riff" })] }),
    bus("return"),
    bus("group", { id: 21 }),
    track({ id: 11, name: "Lead", clips: [clip({ id: 51, name: "Arp" })] }),
  ],
  scenes: [{ id: 7, name: "Intro" }],
});

test("arrows pass over returns and groups between the tracks", async () => {
  const user = await openSession({ project: MIXED });
  screen.getByRole("main").focus();
  await user.keyboard("{ArrowDown}{ArrowRight}");
  expect(button("Lead シーン1 Arp").className).toContain("selected");
  await user.keyboard("{ArrowLeft}");
  expect(button("Bass シーン1 Riff").className).toContain("selected");
});

test("with returns and groups between the tracks, a scene starts by its id", async () => {
  const user = await openSession({ project: MIXED });
  await user.click(screen.getByTitle("Intro"));
  expect(commands()).toEqual([{ type: "scene_launch", scene: { id: 7 } }]);
});

test("at the limit, nothing invites to add another return: the buttons are off and give the reason", async () => {
  const reason = "リターンは 12 本までです";
  const user = await openRouting("Lead", {
    project: changing(ROUTED, 11, { sends: [send(20), send(21)] }),
    refused_adds: [
      {
        role: "return",
        reason: "a project holds at most 12 returns",
        why: { name: "routing", of: { name: "too_many_returns" } },
      },
    ],
  });
  const add = screen.getByRole<HTMLButtonElement>("button", { name: "+ Return" });
  expect([add.disabled, add.title]).toEqual([true, reason]);
  await user.click(add);
  expect(requests()).toEqual([]);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "+ Group" }).disabled).toBe(false);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "+ Track" }).disabled).toBe(false);
  expect(face().getByRole("option", { name: "足せるリターンがない" })).toBeDefined();
  expect(face().getByText(reason)).toBeDefined();
});
