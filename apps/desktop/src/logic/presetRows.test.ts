import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { present } from "../test/present";
import type { PresetEntry } from "../types";
import { contentsOf, omittedText, placeOf, presetRows, titleOf, type Place } from "./presetRows";

const entry = (change: Partial<PresetEntry> = {}): PresetEntry => ({
  name: "Warm",
  state: "ready",
  chain: false,
  devices: ["filter"],
  ...change,
});
const CHAIN: Place = { host: "track", part: null };
const why = (change: Partial<PresetEntry>, place = CHAIN) => presetRows([entry(change)], "", place)[0]?.why;

test("whether it fits is the answer of the app: first for the chain, then for the device that is replaced", () => {
  const misfits: PresetEntry["misfits"] = [
    { hosts: [], parts: ["notes"], reason: "other part" },
    { hosts: ["return", "master"], parts: [], reason: "no place" },
  ];
  expect(why({ misfits })).toBeNull();
  expect(why({ misfits }, { host: "master", part: null })).toBe("no place");
  expect(why({ misfits }, { host: "return", part: "notes" })).toBe("no place");
  expect(why({ misfits }, { host: "track", part: "notes" })).toBe("other part");
  expect(why({ misfits }, { host: "track", part: "audio" })).toBeNull();
});

test("each of the five kinds of chain is refused where the app says so, and only there", () => {
  const hosts: Place["host"][] = ["track", "audio", "return", "group", "master"];
  for (const refused of hosts) {
    const misfits: PresetEntry["misfits"] = [{ hosts: [refused], parts: [], reason: "no place" }];
    const shown = hosts.filter((host) => why({ misfits }, { host, part: null }) !== null);
    expect(shown).toEqual([refused]);
  }
});

test("what cannot be used says why, wherever it is", () => {
  expect(why({ state: "newer", problem: "v9" })).toMatch(/aoto を更新すると.*v9/u);
  expect(why({ state: "unreadable", problem: "bad json" })).toMatch(/読めない.*bad json/u);
  expect(why({ state: "sound_missing", problem: "gone" })).toMatch(/音がライブラリにない.*gone/u);
  expect(why({ state: "sound_damaged", problem: "wrong length" })).toMatch(/壊れている.*wrong length/u);
  expect(why({ state: "sound_unreadable", problem: "denied" })).toMatch(/調べられない.*denied/u);
});

test("nothing fits a place that refuses every preset, and what cannot be used still says its own reason", () => {
  const refusing: Place = { ...CHAIN, refused: "it has a rack" };
  expect(why({}, refusing)).toBe("it has a rack");
  expect(why({ state: "newer", problem: "v9" }, refusing)).toMatch(/v9/u);
});

test("what fits comes first, in the order of the app, and only the user's own readable ones can be edited", () => {
  const rows = presetRows(
    [
      entry({ name: "Old", state: "unreadable" }),
      entry({ name: "factory:Dark" }),
      entry({ name: "Zed", seen: "z" }),
      entry({ name: "Ann", seen: "a" }),
      entry({ name: "Mute", state: "sound_missing", seen: "m" }),
      entry({ name: "Next", state: "newer" }),
    ],
    "",
    CHAIN,
  );
  expect(rows.map(({ name, factory, editable, height }) => [name, factory, editable, height])).toEqual([
    ["factory:Dark", true, false, 38],
    ["Zed", false, true, 38],
    ["Ann", false, true, 38],
    ["Old", false, false, 82],
    ["Mute", false, true, 82],
    ["Next", false, false, 82],
  ]);
});

const found = (typed: string) =>
  presetRows([entry({ name: "factory:Deep" }), entry({ name: "Cafe\u0301" })], typed, CHAIN).map(({ name }) => name);

test("the search looks at the name that is shown, in any case and in any form of the letters", () => {
  expect(found(" DEE ")).toEqual(["factory:Deep"]);
  expect(found("caf\u00E9")).toEqual(["Cafe\u0301"]);
  expect(found("factory")).toEqual([]);
  expect(found("")).toHaveLength(2);
});

test("the words of a row and of the place", () => {
  expect(presetRows([entry({ name: "factory:Deep  Kick" })], "", CHAIN)[0]?.label).toBe("Deep:空白×2:Kick");
  expect(contentsOf(entry({ chain: true, devices: ["instrument", "eq"], sound: "sound-1.wav" }))).toBe(
    "チェーン · Source, EQ · sound-1.wav",
  );
  expect(contentsOf(entry())).toBe("デバイス · Filter");
  expect(contentsOf(entry({ chain: true, devices: [] }))).toBe("チェーン · デバイスなし");
  expect(contentsOf(entry({ devices: [] }))).toBe("");
  const host = track();
  const device = present(host.devices[3]);
  const none = host.devices.find(({ id }) => id === 0);
  expect(titleOf(host, { host: 10, device: null }, none)).toBe("Bass のチェーン全体");
  expect(titleOf(host, { host: 10, device: 5 }, device)).toBe("Bass 4 Filter");
  expect(titleOf(host, { host: 10, device: 5 }, none)).toBe("Bass のデバイス");
  expect(placeOf(host, { device: null })).toEqual({ host: "track", part: null });
  expect(placeOf(host, { device: device.id })).toEqual({ host: "track", part: "audio" });
  expect(omittedText({ folder: "/x", omitted: 3 })).toContain("3 件");
  expect(omittedText({ folder: "/x" })).toBeNull();
});

test("into a chain of a rack goes what could take the place of an effect, and the title names the chain", () => {
  const host = track({ racks: [rackOf(70, chainOfRack(71, []), chainOfRack(72, [present(track().devices[1]).id]))] });
  const aim = { host: 10, device: null, into: { rack: 70, chain: 72 } };
  const [none] = track({ devices: [] }).devices;
  expect(placeOf(host, aim)).toEqual({ host: "track", part: "audio" });
  expect(titleOf(host, aim, none)).toBe("Bass ラック 1 チェーン 2 (名前なし) に足す");
  expect(titleOf(host, { ...aim, into: { rack: 70, chain: 99 } }, none)).toBe("Bass に足す");
});
