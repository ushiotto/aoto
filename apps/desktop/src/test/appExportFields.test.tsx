// 音の書き出しのダイアログの欄: 選んだこと・打ったことが注文に入る、読めないものは戻る。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { serve } from "./appHarness";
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
