// メトロノームの設定の欄: 開け閉め、音量とカウントインの小節数が送る依頼、下の帯の CLI の行、範囲の外の断り。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import {
  answering,
  external,
  gestureKey,
  holdNextAnswer,
  live,
  own,
  renderApp,
  requests,
  sent,
  serve,
} from "./appHarness";
import { settled } from "./chainHarness";
import { playhead, project, runtime, transport, view } from "./fixtures";
import { gesturesOf, stepApp } from "./stepApp";

vi.mock(import("../api"));

/** メトロノームが、この音量・この小節数の文書。 */
const clicking = (level_db: number, count_in_bars: number) =>
  project({ transport: transport({ metronome: { enabled: false, level_db, count_in_bars } }) });

const button = (name: string) => screen.getByRole("button", { name });
const toggle = () => button("メトロノームの設定");
const panel = () => screen.queryByRole("region", { name: "メトロノームの設定" });
const values = () => Array.from(panel()?.querySelectorAll("strong") ?? [], (value) => value.textContent);

async function openPanel() {
  const user = await renderApp();
  await user.click(toggle());
  return user;
}

beforeEach(() => {
  serve(view({ project: clicking(-12, 0) }));
});

test("the panel opens beside the metronome button, in the place of the launch settings, and closes again", async () => {
  const user = await renderApp();
  expect(panel()).toBeNull();
  expect(toggle().getAttribute("aria-expanded")).toBe("false");
  expect(screen.getByRole("combobox", { name: "起動が待つ境界" })).toBeDefined();

  await user.click(toggle());
  expect(toggle().getAttribute("aria-expanded")).toBe("true");
  expect(values()).toEqual(["off", "-12"]);
  expect(screen.queryByRole("combobox", { name: "起動が待つ境界" })).toBeNull();

  await user.keyboard("{Escape}");
  expect(panel()).toBeNull();
  await user.click(toggle());
  await user.click(toggle());
  expect(panel()).toBeNull();
  expect(screen.getByRole("combobox", { name: "起動が待つ境界" })).toBeDefined();
  // 開け閉めするだけでは、何も送らない。
  expect(requests()).toEqual([]);
});

test("the level is stepped by 1 dB from what the project holds, and shows its CLI line", async () => {
  serve(view({ project: clicking(-6.5, 0) }));
  const user = await openPanel();
  expect(values()).toEqual(["off", "-6.5"]);
  await user.click(button("メトロノームの音量を上げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: -5.5 });
  expect(await screen.findByText(`${live("metronome-set-level", 0, own("click:0"))} -- -5.5`)).toBeDefined();
  await user.click(button("メトロノームの音量を下げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: -7.5 });
});

/** 音量を変えた依頼。古い順。 */
const levels = () =>
  requests().filter((request) => request.op === "dispatch" && request.command.type === "metronome_set_level");
/** 送った Command。古い順。 */
const commands = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));

test("steps of the level in quick succession add up and are one undo step", async () => {
  answering(stepApp);
  await openPanel();
  const deliver = holdNextAnswer();
  for (let step = 0; step < 3; step += 1) fireEvent.click(button("メトロノームの音量を下げる"));
  await settled();
  deliver();
  await settled();
  expect(commands()).toEqual([-13, -14, -15].map((db) => ({ type: "metronome_set_level", db })));
  expect(new Set(gesturesOf(requests()))).toEqual(new Set([own("click:0")]));
  expect(values()).toEqual(["off", "-15"]);
});

test("a step of the level after another edit, an undo or a change from the CLI starts from the value that is there", async () => {
  answering(stepApp);
  const user = await openPanel();
  const between = [
    () => user.click(button("カウントインの小節数を上げる")),
    () => user.keyboard("{Meta>}z{/Meta}"),
    () => {
      act(() => {
        external({ project: clicking(-3, 1), revision: 40 }, { op: "show" });
      });
      return Promise.resolve();
    },
  ];
  for (const other of between) {
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ、答えが出そろってから次を押す
    await user.click(button("メトロノームの音量を下げる"));
    // oxlint-disable-next-line no-await-in-loop -- 同じ
    await other();
  }
  await user.click(button("メトロノームの音量を下げる"));
  await settled();
  // CLI の編集のあとは同じ合言葉でも、アプリが段を分ける (crates/aoto-core/tests/history.rs)。
  expect(levels()).toMatchObject([
    { command: { db: -13 }, expected_revision: 0, gesture: own("click:0") },
    { command: { db: -14 }, expected_revision: 2, gesture: own("click:2") },
    { command: { db: -15 }, expected_revision: 4, gesture: own("click:4") },
    { command: { db: -4 }, expected_revision: 40, gesture: own("click:4") },
  ]);
});

test("a level refused at the bottom of the range leaves the next step starting from the bottom", async () => {
  serve(view({ project: clicking(-60, 0) }));
  answering(stepApp);
  const user = await openPanel();
  await user.click(button("メトロノームの音量を下げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: -61 });
  expect(await screen.findByTitle("the metronome level must be between -60 and 6 dB")).toBeDefined();
  await user.click(button("メトロノームの音量を上げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: -59 });
  await settled();
  expect(values()).toEqual(["off", "-59"]);
});

test("a count-in stepped up and at once down again ends at off: the step down is decided when it is sent", async () => {
  answering(stepApp);
  await openPanel();
  const deliver = holdNextAnswer();
  fireEvent.click(button("カウントインの小節数を上げる"));
  // 画面は、まだ off。
  expect(values()[0]).toBe("off");
  fireEvent.click(button("カウントインの小節数を下げる"));
  await settled();
  deliver();
  await settled();
  expect(commands()).toEqual([
    { type: "count_in_set", bars: 1 },
    { type: "count_in_set", bars: 0 },
  ]);
  expect(values()[0]).toBe("off");
  // 待っているものが無くて 0 なら、何も送らない。
  fireEvent.click(button("カウントインの小節数を下げる"));
  await settled();
  expect(requests()).toHaveLength(2);
});

test("closing the panel from inside puts the focus back on its button; from elsewhere the focus stays", async () => {
  const user = await openPanel();
  button("カウントインの小節数を上げる").focus();
  await user.keyboard("{Escape}");
  expect(panel()).toBeNull();
  expect(document.activeElement).toBe(toggle());

  await user.click(toggle());
  button("停止").focus();
  await user.keyboard("{Escape}");
  expect(panel()).toBeNull();
  expect(document.activeElement).toBe(button("停止"));
});

test("the count-in is stepped by one bar, one undo step each, and shows its CLI line", async () => {
  serve(view({ project: clicking(-12, 2) }));
  const user = await openPanel();
  expect(values()).toEqual(["2", "-12"]);
  await user.click(button("カウントインの小節数を上げる"));
  expect(sent()).toEqual({ type: "count_in_set", bars: 3 });
  expect(gestureKey()).toBeUndefined();
  expect(await screen.findByText(live("count-in-set 3"))).toBeDefined();
  await user.click(button("カウントインの小節数を下げる"));
  expect(sent()).toEqual({ type: "count_in_set", bars: 1 });
});

test("a value outside the range is sent, and what the app says about it is shown", async () => {
  serve(view({ project: clicking(6, 4) }));
  const user = await openPanel();
  const refusal = "the count-in is at most 4 bars (0 turns it off)";
  answering({ kind: "rejected", message: refusal });
  await user.click(button("カウントインの小節数を上げる"));
  expect(sent()).toEqual({ type: "count_in_set", bars: 5 });
  expect(await within(screen.getByRole("contentinfo")).findByTitle(refusal)).toBeDefined();
  await user.click(button("メトロノームの音量を上げる"));
  expect(sent()).toEqual({ type: "metronome_set_level", db: 7 });
  // 断られたので、値は元のまま。
  expect(values()).toEqual(["4", "6"]);
});

test("while the count-in is counting, the position in the bar says so", async () => {
  const counting = { ...runtime(), transport: { ...runtime().transport, playing: true, starts: 1, counted_in: true } };
  serve(
    view({ project: clicking(-12, 1), runtime: counting, playhead: playhead({ rolling: false, count_in_left: 3 }) }),
  );
  await renderApp();
  expect(screen.getByLabelText("再生位置").textContent).toBe("count 1:1:000");
});
