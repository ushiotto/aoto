import { expect, test } from "vitest";
import { sourceText, targetText } from "./mapWords";

test("a target is written like the CLI writes it, by number or by id", () => {
  expect(targetText({ type: "device_param", track: 1, device: { id: 12 }, param: "gain_db" })).toBe(
    "device_param/1/id:12/gain_db",
  );
  expect(targetText({ type: "track_mix", track: { id: 7 }, param: "volume_db" })).toBe("track_mix/id:7/volume_db");
  expect(targetText({ type: "send_level", track: 1, to: { id: 9 } })).toBe("send_level/1/id:9");
  expect(targetText({ type: "clip_launch", track: { id: 7 }, scene: 2 })).toBe("clip_launch/id:7/2");
  expect(targetText({ type: "scene_launch", scene: { id: 3 } })).toBe("scene_launch/id:3");
  expect(targetText({ type: "track_arm", track: 4 })).toBe("track_arm/4");
  expect(targetText({ type: "play_stop" })).toBe("play_stop");
});

test("a source is its channel, its control, and its input when it is only that one", () => {
  expect(sourceText({ input: null, channel: 1, control: { cc: 74 } })).toBe("1/cc/74");
  expect(sourceText({ input: "-12", channel: 16, control: { note: 0 } })).toBe("16/note/0/-12");
});
