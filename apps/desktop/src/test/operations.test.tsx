// 画面のどのボタンも、キーの登録簿 (src/logic/keymap.ts) の操作を名乗ること。押して回るのは operations1.test.tsx から (src/test/operationPresses.ts)。
import { render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { OpButton } from "../components/OpButton";
import { answerDialogs, buttons, operationOf, PARTS, show } from "./operationPresses";
import { SCREENS } from "./operationScreens";
import { nameOf } from "./screenSteps";
import { partsIn } from "./sweepParts";

vi.mock(import("../api"));

answerDialogs();

test("every part of the buttons is pressed by a file of its own", () => {
  expect(partsIn(/^operations\d+\.test\.tsx$/u, "pressButtons")).toEqual(
    Array.from({ length: PARTS }, (_, part) => part + 1),
  );
});

test.each(Object.keys(SCREENS))("every button on %s names a registered operation", async (name) => {
  await show(name);
  const strangers = buttons().filter((element) => operationOf(element) === undefined);
  expect(
    strangers.map((element) => nameOf(element)),
    "ボタンは src/components/OpButton.tsx で描き、`operation` に src/logic/keymap.ts の操作の id を書いてください。",
  ).toEqual([]);
});

test("a button cannot name an operation that is not in the table", () => {
  // @ts-expect-error -- 登録簿に無い名前は、型が通らない
  render(<OpButton operation="both_panels">Both</OpButton>);
  expect(operationOf(screen.getByRole("button"))).toBeUndefined();
});
