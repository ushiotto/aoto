// 割り当てられると名乗る部品のすべて: 先が、そのプロジェクトにあり、部品の操作と同じことをする。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { mappables, MAPPED_OPERATIONS } from "../logic/mapTargets";
import { renderApp, serve } from "./appHarness";
import { bus, clip, project, track, view } from "./fixtures";
import { chainOfRack, macroOf, rackOf } from "./rackFixtures";

vi.mock(import("../api"));

const RACK = { ...rackOf(70, chainOfRack(71, [1004])), macros: [macroOf(90)] };
const SEND = { to: 20, level_db: -6, pre: false };
const SONG = project({
  tracks: [track({ clips: [clip({ name: "Riff" }), null], sends: [SEND], racks: [RACK] }), bus("return")],
});
/** 画面の部品が名乗る先: その種類と、その部品の操作 (ボタンのときだけ)。 */
const named = () =>
  Array.from(document.querySelectorAll<HTMLElement>("[data-map]")).map(({ dataset }) => ({
    name: dataset["map"] ?? "",
    kind: mappables(SONG).get(dataset["map"] ?? "")?.target.type,
    operation: dataset["operation"],
  }));

test("every part that says it can be mapped names a target of the project and the operation it does", async () => {
  serve(view({ project: SONG }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  const chain = named();
  await user.click(screen.getByRole("button", { name: /^Bass の行き先/u }));
  const parts = [...chain, ...named()];
  expect(parts.filter(({ kind }) => kind === undefined)).toEqual([]);
  const operations = new Map<string | undefined, string>(Object.entries(MAPPED_OPERATIONS));
  const buttons = parts.filter(({ operation }) => operation !== undefined);
  expect(buttons.filter(({ kind, operation }) => operations.get(kind) !== operation)).toEqual([]);
  const kinds = new Set<string | undefined>(parts.map(({ kind }) => kind));
  // 部品のないものは、名前で選ぶ (unseenTargets)。
  const missing = Object.keys(MAPPED_OPERATIONS).filter((kind) => !kinds.has(kind));
  expect(missing.toSorted()).toEqual(["play_stop", "track_stop"]);
});
