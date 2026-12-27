// キーの登録簿 (src/logic/keymap.ts) が、画面のできることの一覧であり続けること。
// - 表に間違いが無い (同じ場所に同じキーが 2 つ無い、送る操作には CLI の行がある、画面だけの操作には理由がある)。
// - 画面が送れる Command とファイル操作は、どれも表に載っている (キーが無くても、行き方が書いてある)。
// - 表に載っている Command は、どれも画面が本当に送れる。
// キーのリスナーが 1 つだけであることと、どのボタンも操作を名乗ることは、lint (lint/operations.ts) が見る。
import { expect, test } from "vitest";
import { cliOnly } from "../cliOnly";
import { registeredCommands, registeredFileActions, registryProblems } from "../logic/keyGuard";
import { OPERATIONS } from "../logic/keymap";
import { FILE_ACTIONS } from "../logic/fileRequests";
import { commandBuilders, commandVariants, guiSources, isCalled } from "./sources";

const sources = guiSources().filter(({ path }) => path !== "cliOnly.ts");
const variants = commandVariants();
/** 画面のコードが組み立てて、使っている Command (src/test/parity.test.ts と同じ数え方)。 */
const reachable = new Set(
  commandBuilders(sources, variants)
    .filter((builder) => isCalled(builder, sources))
    .flatMap((builder) => builder.variants),
);
const registered = registeredCommands();

test("the registry has no duplicate chords, no operation without a CLI line and no unexplained UI-only operation", () => {
  expect(registryProblems(OPERATIONS), "src/logic/keymap.ts の表を直してください。").toEqual([]);
});

test("every Command the screen can send is in the registry", () => {
  const missing = Array.from(reachable).filter((variant) => !registered.includes(variant));
  expect(
    missing,
    [
      `画面が送れるのに、キーの登録簿に載っていない Command があります: ${missing.join(", ")}`,
      "src/logic/keymap.ts の OPERATIONS に、その操作の行を足してください。キーを付けないなら `button(...)` (値が決まっている)",
      "か `pointer(...)` (対象や値をポインターで決める。キーボードでの行き方を書く)。ショートカットの一覧と docs/shortcuts.md に出ます。",
    ].join("\n"),
  ).toEqual([]);
});

test("every Command in the registry is one the screen really sends", () => {
  const unknown = registered.filter((variant) => !reachable.has(variant));
  expect(
    unknown,
    `キーの登録簿に、画面が送れない Command があります: ${unknown.join(", ")}。src/logic/ に組み立てる関数が無いか、名前が違います。`,
  ).toEqual([]);
  const cliOnlyListed = registered.filter((variant) => Object.hasOwn(cliOnly, variant));
  expect(
    cliOnlyListed,
    `キーの登録簿にあるのに、src/cliOnly.ts に「画面に無い」と載っている Command があります: ${cliOnlyListed.join(", ")}。`,
  ).toEqual([]);
});

test("every file action the screen offers is in the registry, and nothing else", () => {
  expect(
    new Set(registeredFileActions()),
    "src/logic/fileRequests.ts の FILE_ACTIONS と、src/logic/keymap.ts の `file(...)` の行を、同じにしてください。",
  ).toEqual(new Set(FILE_ACTIONS));
});

test("every operation that repeats is relative or local, never a file action", () => {
  const repeating = OPERATIONS.filter((operation) => operation.repeat).map((operation) => operation.id);
  expect(repeating).toEqual([
    "undo",
    "redo",
    "slot_select",
    "note_nudge",
    "envelope_step",
    "envelope_step_fine",
    "envelope_next",
    "envelope_previous",
    "envelope_extend",
    "envelope_extend_back",
    "wave_zoom_in",
    "wave_zoom_out",
    "warp_marker_step",
    "warp_marker_step_fine",
    "warp_marker_hop",
    "warp_marker_next",
    "warp_marker_previous",
    "lfo_step",
    "lfo_step_fine",
    "param_step",
    "param_step_fine",
    "device_shift",
    "focus_next",
    "focus_previous",
  ]);
});
