// いつも出ている、文字を打つ欄すべて: 断られたら、欄は本当のことを言い、同じものをもう 1 度送れる。Escape は、打ちかけを捨てる。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, renderApp, requests, serve } from "./appHarness";
import { chainApp, settled } from "./chainHarness";
import { states } from "./clipHarness";
import { view } from "./fixtures";
import { guiSources } from "./sources";
import { FIELDS, SENDS_NOTHING, openWarp, SONG } from "./typedFields";
import { TEMPO } from "./warpHarness";

vi.mock(import("../api"));

const field = (name: string | RegExp) => screen.getByRole<HTMLInputElement>("textbox", { name });
const refuseAll = () => {
  answering(() => ({ kind: "rejected", message: "out of range" }));
};

beforeEach(() => {
  serve(view({ project: SONG, samples: states() }));
  answering(chainApp);
});

type One = (typeof FIELDS)[number];
type User = Awaited<ReturnType<typeof renderApp>>;
/** 断られる文字を打って Enter。戻り値は、欄が本当のことを言っているか (いまの値か、断られたものだというしるし)。 */
async function attempt(user: User, one: One): Promise<boolean> {
  await user.clear(field(one.name));
  await user.type(field(one.name), `${one.typed}{Enter}`);
  await settled();
  const { value } = field(one.name);
  return value === one.shown || field(one.name).getAttribute("aria-invalid") === "true";
}
/** 欄 (両端のあるものは、その組) を出る。 */
async function leave(user: User) {
  await user.tab();
  await user.tab();
  await settled();
}

test.each(FIELDS)("$name of $file says what is there after a refusal, and takes the same text again", async (one) => {
  const user = await renderApp();
  await one.open();
  refuseAll();
  const before = requests().length;
  expect(await attempt(user, one)).toBe(true);
  await leave(user);
  expect(field(one.name).value).toBe(one.shown);
  expect(field(one.name).getAttribute("aria-invalid")).toBe("false");
  expect(requests()).toHaveLength(before + 1);
  expect(await attempt(user, one)).toBe(true);
  expect(requests()).toHaveLength(before + 2);
});

const PAIRED: ReadonlySet<string> = new Set(["LoopControls", "PunchControls", "MappingRange", "MacroTargets"]);
test.each(FIELDS.filter(({ file }) => !PAIRED.has(file)))(
  "$name of $file has nothing to be sent with it, so it says at once what is there",
  async (one) => {
    const user = await renderApp();
    await one.open();
    refuseAll();
    await attempt(user, one);
    expect(document.activeElement).toBe(field(one.name));
    expect(field(one.name).value).toBe(one.shown);
  },
);

test.each(FIELDS)("$name of $file shows what is there when the refusal comes after the field was left", async (one) => {
  const user = await renderApp();
  await one.open();
  refuseAll();
  await user.clear(field(one.name));
  await user.type(field(one.name), one.typed);
  field(one.name).blur();
  await settled();
  expect(field(one.name).value).toBe(one.shown);
});

test.each(FIELDS)("Escape throws away what was typed in $name of $file, and leaves the field open", async (one) => {
  const user = await renderApp();
  await one.open();
  const before = requests().length;
  await user.clear(field(one.name));
  await user.type(field(one.name), `${one.typed}{Escape}`);
  expect(field(one.name).value).toBe(one.shown);
  await leave(user);
  expect(requests()).toHaveLength(before);
});

test.each(FIELDS)(
  "Escape while text is being composed in $name of $file sends nothing on leaving, unless more is typed",
  async (one) => {
    const user = await renderApp();
    await one.open();
    const before = requests().length;
    const compose = async () => {
      await user.clear(field(one.name));
      await user.type(field(one.name), one.typed);
      fireEvent.keyDown(field(one.name), { key: "Escape", isComposing: true });
      // 変換をやめただけで、打ったものは、まだ欄にある。
      expect(field(one.name).value).toBe(one.typed);
    };
    await compose();
    await leave(user);
    expect(field(one.name).value).toBe(one.shown);
    expect(requests()).toHaveLength(before);
    await compose();
    await user.type(field(one.name), "0{Backspace}");
    await leave(user);
    expect(requests()).toHaveLength(before + 1);
  },
);

test("a text that comes to the value already there is shown as that value", async () => {
  const user = await renderApp();
  await openWarp();
  await user.clear(field(TEMPO));
  await user.type(field(TEMPO), "0120{Enter}");
  await settled();
  expect(field(TEMPO).value).toBe("120");
});

/** 欄を使う部品。 */
const users = () =>
  guiSources()
    .filter(({ path, text }) => /<(?:ValueInput|RangeInputs)\b/u.test(text) && !path.endsWith("/TextFields.tsx"))
    .map(({ path }) => path.replace(/^components\/(?<name>\w+)\.tsx$/u, "$<name>"));

test("every part that shows such a field is in the list above", () => {
  expect(
    new Set(users()),
    "文字を打つ欄を足したら、src/test/typedFields.ts の FIELDS に足してください (断られたあと、欄がいまの値に戻ること)。",
  ).toEqual(new Set<string>([...FIELDS.map(({ file }) => file), ...SENDS_NOTHING]));
});
