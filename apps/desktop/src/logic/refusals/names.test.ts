import { expect, test } from "vitest";
import { CUTOFF, NAMES } from "../../test/refusals";

test("a name if the screen has one, else the number, else only that it is meant", () => {
  expect(NAMES.track("master")).toBe("マスター");
  expect([NAMES.track(1), NAMES.track(5), NAMES.track({ id: 5 })]).toEqual(["「Bass」", "トラック 5 ", "そのトラック"]);
  expect(NAMES.chain(8)).toBe("「Bass ラック 1 チェーン 1 Dry」");
});

test("what a line moves", () => {
  expect(NAMES.target(CUTOFF)).toBe("「Bass 4 Filter」の「Cutoff」");
  expect(NAMES.target({ type: "track_mix", param: "pan" })).toBe("「パン」");
  expect(NAMES.target({ type: "send_level", to: 2 })).toBe("「Room」へのセンド");
});

test("a place in the document", () => {
  expect(NAMES.place({ name: "device", of: { track: "master", device: 2 } })).toBe("マスターのデバイス 2 ");
  expect(NAMES.place({ name: "slot", of: { track: 1, scene: 3 } })).toBe("「Bass」のシーン 3 ");
  expect(NAMES.place({ name: "placed_note", of: { track: 1, placement: 2, note: 3 } })).toBe(
    "「Bass」の曲の配置 2 のノート 3 ",
  );
});
