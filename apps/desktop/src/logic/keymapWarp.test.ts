// ワープのマーカーの帯のキーは、その帯で選んだマーカーだけに届き、欄の外では、もとの意味のまま。
import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { BREAK } from "../test/clipFixtures";
import { AT, MARKERS, REFS, warpSong } from "../test/warpFixtures";
import { commandsOf } from "./action";
import { focusOf, type Seen } from "./keyFocus";
import { resolve } from "../test/defaultKeys";
import { shortcutOf } from "./keyHelp";
import { OPERATIONS } from "./keymap";
import { createTrail } from "./markerTrail";

const project = warpSong();
const state = { view: view({ project }), selected: { track: 90, scene: 1 }, lifted: null };
const marker = {
  at: AT,
  source: BREAK.source,
  marker: MARKERS[1],
  trail: createTrail(),
  hits: [30_000],
  known: { start: 0, end: 48_000 },
};
const pressed = (
  key: string,
  more: object = {},
  chosen: typeof marker | null = marker,
  area: "warp" | "clip" = "warp",
) =>
  resolve(
    {
      key,
      metaKey: false,
      shiftKey: false,
      altKey: false,
      ctrlKey: false,
      isComposing: false,
      repeat: false,
      ...more,
    },
    { area, field: null, note: null, marker: chosen, local: ["next", "previous"] },
    state,
  );

/** そのキーで送るもの。1 つずつが、Undo の 1 段。 */
function sent(key: string) {
  const effect = pressed(key)?.effect;
  if (effect?.kind !== "actions") return [];
  return effect.actions.map((action) => ("alone" in action ? commandsOf(action, project) : null));
}

const STRIPS = new Map<string | null, typeof marker>([["strip", marker]]);

test("delete takes the chosen marker as one step of its own, and never by holding the key", () => {
  for (const key of ["Backspace", "Delete"]) {
    expect(pressed(key)).toMatchObject({ id: "warp_marker_remove", effect: { kind: "actions" } });
  }
  expect(sent("Delete")).toEqual([[{ type: "warp_marker_remove", ...REFS, marker: 2 }]]);
  expect(pressed("Delete", { repeat: true })).toEqual({ id: "warp_marker_remove", effect: null });
  expect(pressed("Delete", {}, null)).toEqual({ id: "warp_marker_remove", effect: null });
});

test("⌘ and the arrows choose the neighbours, only in the strip", () => {
  const [next, previous] = ["ArrowRight", "ArrowLeft"].map((key) => pressed(key, { metaKey: true })?.effect);
  expect(next).toEqual({ kind: "ui", op: { type: "local", op: "next" } });
  expect(previous).toEqual({ kind: "ui", op: { type: "local", op: "previous" } });
  expect(pressed("ArrowRight", { metaKey: true }, marker, "clip")?.id).not.toBe("warp_marker_next");
  expect(shortcutOf("warp_marker_next", OPERATIONS)).toBe("⌘→");
});

/** そのキーで、続けて動かすもの。 */
function stepped(key: string, more: object = {}, chosen: typeof marker | null = marker) {
  const effect = pressed(key, more, chosen)?.effect;
  if (effect?.kind !== "actions") return [];
  return effect.actions.flatMap((action) => ("steps" in action ? [[action.within, commandsOf(action, project)]] : []));
}

const to = (frame: number) => [[marker.trail, [{ type: "warp_marker_move", ...REFS, marker: 2, frame, beat: 1 }]]];

test("the arrows move the chosen marker, and the steps of one choice belong together", () => {
  expect(stepped("ArrowRight", { repeat: true })).toEqual(to(24_480));
  expect(stepped("ArrowLeft", { shiftKey: true })).toEqual(to(23_952));
  expect(stepped("ArrowRight", { altKey: true })).toEqual(to(30_000));
  expect(stepped("ArrowRight", {}, null)).toEqual([]);
  expect(shortcutOf(["warp_marker_hop_left", "warp_marker_hop_right"], OPERATIONS)).toBe("⌥← / ⌥→");
});

/** 帯 1 つだけが、選んだマーカーを言う画面。 */
const targets = {
  offered: () => [],
  pickedIn: () => null,
  markerIn: (id: string | null) => STRIPS.get(id) ?? null,
  notesIn: () => ({ notes: null }),
  lfoIn: () => null,
};

test("the strip says which marker is chosen, and only for its own element", () => {
  const seen: Seen = { tag: "div", type: null, editable: null, area: "warp", note: null, target: "strip" };
  expect(focusOf([seen], false, targets)).toMatchObject({ area: "warp", marker });
  expect(focusOf([{ ...seen, target: null }, seen], false, targets).marker).toBeNull();
});
