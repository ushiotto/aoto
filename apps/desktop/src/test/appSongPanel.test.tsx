// 曲の画面から、トラックの欄 (デバイスチェーンか、行き先) を開くこと。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Project } from "../types";
import { renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project, track, view } from "./fixtures";
import { placement } from "./songRoll";

vi.mock(import("../api"));

const withSong = (id: number, name: string, at: number) => ({
  ...track({ id, name }),
  song: { at: 1, placements: [placement(at, 0, 8)] },
});
const PAD = track({ id: 12, name: "Pad" });
const SONG: Project = { ...project({ tracks: [] }), tracks: [withSong(10, "Bass", 60), withSong(11, "Lead", 61), PAD] };

const open = async () => {
  serve(view({ project: SONG }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Song" }));
  return user;
};
const nameOf = (name: string) => screen.getByRole("button", { name: `${name} の欄 (デバイスチェーンと行き先)` });
/** 開いている欄の、面とトラック。 */
const shown = () => {
  const panel = document.querySelector("section.chain");
  return panel && [panel.getAttribute("aria-label"), panel.querySelector("strong")?.textContent];
};
const pressed = () => ["Bass", "Lead", "Pad"].map((name) => nameOf(name).getAttribute("aria-pressed"));
const chosen = () => document.querySelectorAll(".song-chosen").length;

test("the name in a row opens and closes the panel of its track, on the face used last, and sends nothing", async () => {
  const user = await open();
  expect([shown(), pressed()]).toEqual([null, ["false", "false", "false"]]);
  await user.click(nameOf("Bass"));
  expect([shown(), pressed()]).toEqual([
    ["デバイスチェーン", "Bass"],
    ["true", "false", "false"],
  ]);
  await user.click(screen.getByRole("button", { name: "行き先の面" }));
  // 配置のないトラックでも。
  await user.click(nameOf("Pad"));
  expect([shown(), pressed()]).toEqual([
    ["行き先", "Pad"],
    ["false", "false", "true"],
  ]);
  await user.click(nameOf("Pad"));
  expect(shown()).toBeNull();
  await user.click(nameOf("Lead"));
  expect(shown()).toEqual(["行き先", "Lead"]);
  expect(requests()).toEqual([]);
});

test("the name can be reached and pressed with the keys, and the chosen placements stay chosen", async () => {
  const user = await open();
  act(() => {
    screen.getByRole("main", { name: "曲" }).focus();
  });
  await user.keyboard("{Meta>}a{/Meta}");
  await settled();
  expect(chosen()).toBe(2);
  act(() => {
    nameOf("Lead").focus();
  });
  await user.tab();
  expect(document.activeElement).toBe(nameOf("Pad"));
  await user.keyboard("{Enter}");
  expect(shown()?.[1]).toBe("Pad");
  expect(chosen()).toBe(2);
  expect(document.activeElement).toBe(nameOf("Pad"));
  await user.keyboard("{Enter}");
  expect(shown()).toBeNull();
  expect(chosen()).toBe(2);
});
