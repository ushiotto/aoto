// 音の書き出しのダイアログの欄: 選んだこと・打ったことが注文に入る、読めないものは戻る。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, serve } from "./appHarness";
import { choose, dialog, open, ORDER, OUT, press, sent, type } from "./exportHarness";
import { view } from "./fixtures";
import { present } from "./present";

vi.mock(import("../api"));

beforeEach(() => {
  serve(view({ path: "/music/night.aoto" }));
  vi.mocked(api.pickFileToExport).mockReset().mockResolvedValue(OUT);
});

test("the range, the tail and the click go into the order", async () => {
  await open();
  choose("書き出すもの", "song");
  type("書き出す範囲の始まり", "2:1");
  type("書き出す範囲の終わり", "16");
  choose("余韻", "silent");
  type("余韻の上限", "5");
  choose("書き出すサンプルレート", "96000");
  await press("メトロノームも入れる");
  await press("書き出す…");
  expect(sent()).toEqual([
    {
      op: "export",
      order: {
        ...ORDER,
        what: { type: "song", from: { bar: 2, beat: 1, tick: 0 }, to: 16 },
        tail: { type: "silent", limit: 5 },
        click: true,
        sample_rate: 96000,
      },
    },
  ]);
});

test("Escape in a field gives up what was typed first, and closes the dialog only then", async () => {
  await open();
  const field = dialog().getByRole("textbox", { name: "書き出す長さ" });
  field.focus();
  fireEvent.change(field, { target: { value: "9" } });
  fireEvent.keyDown(field, { key: "Escape" });
  expect(field).toHaveProperty("value", "4");
  fireEvent.keyDown(field, { key: "Escape" });
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("what cannot be read goes back to the value that was there, and an empty end is the whole song", async () => {
  await open();
  type("書き出す長さ", "0");
  expect(dialog().getByRole("textbox", { name: "書き出す長さ" })).toHaveProperty("value", "4");
  choose("書き出すもの", "song");
  await press("ループの範囲");
  const end = dialog().getByRole("textbox", { name: "書き出す範囲の終わり" });
  const { value } = present(end.closest("input"));
  expect(value).not.toBe("");
  type("書き出す範囲の終わり", "later");
  expect(end).toHaveProperty("value", value);
  type("書き出す範囲の終わり", "");
  expect(end).toHaveProperty("value", "");
});

test("stems ask for a new folder, and the choice of a file and of a folder are not mixed up", async () => {
  const [FOLDER, PICKED] = ["/music/night stems", "/music/takes/one"];
  vi.mocked(api.pickNewFolder).mockReset().mockResolvedValue(PICKED);
  await open();
  answering({ kind: "rejected", message: "something is already there" });
  await press("書き出す…");
  await press("トラックごとにも分ける");
  // ファイルとして選んだ保存先には、書かない。
  await press("書き出す…");
  expect(api.pickNewFolder).toHaveBeenCalledWith(FOLDER);
  expect(sent()).toEqual([
    { op: "export", order: ORDER },
    { op: "export", order: { ...ORDER, out: PICKED, stems: true } },
  ]);
  // 断られたら、理由と保存先が残る。
  expect(dialog().getByRole("alert").textContent).toContain("something is already there");
  expect(dialog().getByText("保存先: one")).toBeDefined();
  // 書けたら、次は、書いたフォルダではなく、また新しい名前から。
  const silence = {
    peak_db: null,
    rms_db: null,
    samples_over_0db: 0,
    lufs: null,
    loudness_range: null,
    true_peak_db: null,
  };
  answering({ exported: { frames: 1, seconds: 1, ...silence } });
  await press("書き出す");
  vi.mocked(api.pickNewFolder).mockClear();
  fireEvent.click(screen.getByRole("button", { name: "音を書き出す" }));
  await press("書き出す…");
  expect(api.pickNewFolder).toHaveBeenCalledWith(FOLDER);
  expect(api.pickFileToExport).toHaveBeenCalledTimes(1);
});

test("the levels and the dither go into the order, and the dither is offered only where values are rounded", async () => {
  await open();
  expect(dialog().queryByRole("button", { name: "ディザー" })).toBeNull();
  expect(dialog().queryByRole("textbox", { name: "そろえるピーク" })).toBeNull();
  choose("形式", "i24");
  await press("ディザー");
  await press("ピーク");
  type("そろえるピーク", "3");
  expect(dialog().getByRole("textbox", { name: "そろえるピーク" })).toHaveProperty("value", "-1");
  type("そろえるピーク", "-0.5");
  await press("LUFS");
  type("そろえる LUFS", "-9");
  await press("True Peak");
  await press("書き出す…");
  const level = { normalize: -0.5, lufs: -9, true_peak: -1 };
  expect(sent()).toEqual([{ op: "export", order: { ...ORDER, format: "i24", ...level, dither: true } }]);
});
