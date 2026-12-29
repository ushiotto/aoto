// 音の書き出しのダイアログを動かす手順 (appExport.test.tsx、appExportFields.test.tsx)。
import { fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { ExportOrder, Request } from "../types";
import { renderApp } from "./appHarness";
import { settled } from "./chainHarness";

export const OUT = "/music/night.wav";
/** はじめの画面 (セッション) で、何も変えずに書き出す注文。 */
export const ORDER: ExportOrder = {
  out: OUT,
  what: { type: "launched", scene: { id: 1 }, bars: 4 },
  click: false,
  sample_rate: 48000,
  format: "f32",
};
export const REQUEST: Request = { op: "export", order: ORDER };

export const dialog = () => within(screen.getByRole("alertdialog"));
export const press = async (name: string | RegExp) => {
  fireEvent.click(dialog().getByRole("button", { name }), { detail: 1 });
  await settled();
};
export const choose = (name: string, value: string) => {
  fireEvent.change(dialog().getByRole("combobox", { name }), { target: { value } });
};
export const type = (name: string, value: string) => {
  const field = dialog().getByRole("textbox", { name });
  fireEvent.focus(field);
  fireEvent.change(field, { target: { value } });
  fireEvent.keyDown(field, { key: "Enter" });
};
export const sent = () =>
  vi
    .mocked(api.execute)
    .mock.calls.map(([request]) => request)
    .filter(({ op }) => op === "export");
export const open = async () => {
  await renderApp();
  fireEvent.click(screen.getByRole("button", { name: "音を書き出す" }));
};
/** 書き出しの帯に出ている結果。 */
export const news = () => screen.queryByRole("region", { name: "音の書き出し" })?.querySelector("output") ?? null;
