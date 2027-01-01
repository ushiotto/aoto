import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { resolve } from "../test/defaultKeys";
import type { Area } from "./keyPress";

const pressed = (key: string, area: Area = "clip", shiftKey = false) =>
  resolve(
    { key, shiftKey, metaKey: false, altKey: false, ctrlKey: false, isComposing: false, repeat: false },
    { area, field: null, note: null, local: ["zoom_in", "zoom_out", "zoom_whole"] },
    { view: view(), selected: { track: 90, scene: 1 }, lifted: null },
  );
const zoom = (id: string, op: string) => ({ id, effect: { kind: "ui", op: { type: "local", op } } });

test("+, - and 0 zoom the wave from its handles and from the strip, on either keyboard", () => {
  expect(pressed("+", "clip", true)).toEqual(zoom("wave_zoom_in", "zoom_in"));
  expect([pressed("+"), pressed("="), pressed("=", "warp")]).toEqual([
    zoom("wave_zoom_in", "zoom_in"),
    zoom("wave_zoom_in", "zoom_in"),
    zoom("wave_zoom_in", "zoom_in"),
  ]);
  expect([pressed("-"), pressed("0", "warp")]).toEqual([
    zoom("wave_zoom_out", "zoom_out"),
    zoom("wave_whole", "zoom_whole"),
  ]);
  expect(pressed("0", "grid")?.id).not.toBe("wave_whole");
});
