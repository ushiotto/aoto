import { expect, test } from "vitest";
import { formatChord, shortcutMarkdown, shortcutOf, shortcutRows, tooltipOf } from "./keyHelp";
import { OPERATIONS } from "./keymap";

test("a chord is written the macOS way", () => {
  expect(formatChord({ key: "s", meta: true, shift: true })).toBe("⇧⌘S");
  expect(formatChord({ key: "z", meta: true })).toBe("⌘Z");
  expect(formatChord({ key: " " })).toBe("Space");
  expect(formatChord({ key: "Escape" })).toBe("Esc");
  expect(formatChord({ key: "ArrowLeft" })).toBe("←");
  expect(formatChord({ key: "Tab", shift: true })).toBe("⇧Tab");
  expect(formatChord({ key: "ArrowLeft", alt: true })).toBe("⌥←");
  expect(formatChord({ key: "F2" })).toBe("F2");
  expect(formatChord({ key: ",", meta: true })).toBe("⌘,");
});

test("the list has one row per operation, in the table's order, with keys, place and CLI", () => {
  const rows = shortcutRows(OPERATIONS);
  expect(rows.map((row) => row.id)).toEqual(OPERATIONS.map((operation) => operation.id));
  const row = (id: string) => rows.find((candidate) => candidate.id === id);
  expect(row("save")).toEqual({
    id: "save",
    label: "保存",
    keys: "⌘S",
    where: "どこでも",
    cli: "aoto --live save",
  });
  expect(row("close")).toMatchObject({ keys: "⌘W / ⌘Q", cli: "aoto --live quit [--discard]" });
  expect(row("undo")).toMatchObject({ keys: "⌘Z", cli: "aoto --live undo" });
  expect(row("play_stop")).toMatchObject({
    keys: "Space",
    where: "どこでも",
    cli: "aoto --live transport-toggle",
  });
  expect(row("clip_delete")).toMatchObject({ keys: "⌫ / ⌦", where: "セッション", cli: "aoto --live clip-clear" });
  expect(row("note_nudge_left")).toMatchObject({ keys: "←", where: "ピアノロール" });
  expect(row("lfo_step_up")).toMatchObject({ keys: "→ / ↑", where: "LFO のつまみ" });
  expect(row("cancel")).toMatchObject({ keys: "Esc", where: "どこでも・ダイアログ", cli: "" });
  // キーの無い操作は、キーボードでの行き方が出る。
  expect(row("track_add")).toMatchObject({
    keys: "",
    where: "Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも",
  });
  expect(row("note_add")).toMatchObject({ keys: "", where: "ポインターで位置を決める。キーボードからは CLI" });
});

test("a button's tooltip is the operation's name and its keys, both from the table", () => {
  expect(tooltipOf("save_as", OPERATIONS)).toBe("別名で保存 (⇧⌘S)");
  expect(tooltipOf("undo", OPERATIONS)).toBe("取り消す (⌘Z)");
  expect(tooltipOf("track_add", OPERATIONS)).toBe("トラックを足す");
  expect(tooltipOf("no_such_operation", OPERATIONS)).toBe("");
  expect(shortcutOf("redo", OPERATIONS)).toBe("⇧⌘Z");
  expect(shortcutOf("scene_add", OPERATIONS)).toBe("(キーなし)");
  expect(shortcutOf(["note_nudge_left", "scene_add", "note_nudge_right"], OPERATIONS)).toBe("← / →");
  expect(shortcutOf("no_such_operation", OPERATIONS)).toBe("(キーなし)");
});

test("a tooltip is made from its own operation: every empty slot asks for one at every answer", () => {
  const others = OPERATIONS.filter(({ id }) => id !== "undo").map(({ id, label, areas, repeat, produces }) => ({
    id,
    label,
    areas,
    repeat,
    produces,
    get chords(): never {
      throw new Error(`${id} was read`);
    },
  }));
  const operations = [...others, ...OPERATIONS.filter(({ id }) => id === "undo")];
  expect(tooltipOf("undo", operations)).toBe("取り消す (⌘Z)");
  expect(shortcutOf("undo", operations)).toBe("⌘Z");
});

test("the Markdown table has a row per operation and marks what is missing with a dash", () => {
  const lines = shortcutMarkdown(OPERATIONS).split("\n");
  expect(lines).toHaveLength(OPERATIONS.length + 2);
  expect(lines[0]).toBe("| 操作 | キー | 効く場所 / キーボードでの行き方 | 同じ操作の CLI |");
  expect(lines).toContain("| 保存 | ⌘S | どこでも | `aoto --live save` |");
  expect(lines).toContain(
    "| トラックを足す | — | Tab でボタンへ移り、Enter か Space。キーを付けると: どこでも | `aoto --live track-add` |",
  );
  expect(lines.find((line) => line.startsWith("| 音声の設定を開く・閉じる"))).toBe(
    "| 音声の設定を開く・閉じる | ⌘, | どこでも | — |",
  );
});

/** GitHub の表のマスの数: 逃がしていない `|` の数で決まる (`\`` の中のものも、マスを終わらせる)。 */
const cellsOf = (line: string) => line.split(/(?<!\\)\|/u).length;

test("every row has the cells of the head, also where a command has a bar in it", () => {
  const [head = "", ...rows] = shortcutMarkdown(OPERATIONS).split("\n");
  expect(rows.filter((row) => cellsOf(row) !== cellsOf(head))).toEqual([]);
  expect(shortcutMarkdown(OPERATIONS)).toContain(
    "[--replaces <DEVICE> \\| --replaces-rack <RACK> \\| --chain <none \\| RACK.CHAIN>]",
  );
});
