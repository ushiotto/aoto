import { expect, test } from "vitest";
import { button, file, pointer, request, screenOnly, selected } from "./keyRow";
import { UNDO } from "./trackCommands";

test("a row without a key has no place until the register gives it one", () => {
  const produces = { kind: "actions", commands: ["undo"], build: () => [UNDO] } as const;
  const rows = [
    button("b", "ボタン", ["undo"], UNDO),
    pointer("p", "ポインター", ["undo"], "Tab"),
    screenOnly("s", "画面", "画面だけ"),
    request("r", "依頼", ["meter_reset"], "aoto --live meter-reset"),
    selected("c", "選んだもの", produces),
  ];
  for (const row of rows) expect(row).toMatchObject({ chords: [], areas: [], repeat: false });
  expect(rows.map(({ id, produces: { kind } }) => `${id} ${kind}`)).toEqual([
    "b actions",
    "p pointer",
    "s ui",
    "r request",
    "c actions",
  ]);
});

test("closing is the only file operation whose key is fixed: the menu has it too", () => {
  expect(file("close", "閉じる", []).fixed).toBe("menu");
  expect(file("save", "保存", []).fixed).toBeUndefined();
});
