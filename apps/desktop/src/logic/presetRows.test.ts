import { expect, test } from "vitest";
import { track } from "../test/fixtures";
import { chainOfRack, rackOf } from "../test/rackFixtures";
import { present } from "../test/present";
import { DIALOG_SCRIPTS } from "../../visual/scripts/dialogs";
import type { DocumentScript } from "../../visual/stage";
import type { PresetEntry } from "../types";
import { contentsOf, omittedText, placeOf, presetRows, titleOf, type Place, type PresetRow } from "./presetRows";

const entry = (change: Partial<PresetEntry> = {}): PresetEntry => ({
  name: "Warm",
  state: "ready",
  kind: "device",
  devices: ["filter"],
  ...change,
});
const CHAIN: Place = { host: "track", part: null };
/** 見出しを除いた行。 */
const rowsOf = (entries: readonly PresetEntry[], typed = "", place = CHAIN): PresetRow[] =>
  presetRows(entries, typed, place).filter((row) => "name" in row);
/** 当てられない理由。当てられるなら null。 */
function why(change: Partial<PresetEntry>, place = CHAIN): string | null {
  const [row] = rowsOf([entry(change)], "", place);
  return row === undefined || row.use === "fits" ? null : row.why;
}

test("whether it fits is the answer of the app: first for the chain, then for the device that is replaced", () => {
  const misfits: PresetEntry["misfits"] = [
    { hosts: [], parts: ["notes"], reason: "other part" },
    { hosts: ["return", "master"], parts: [], reason: "no place" },
  ];
  expect(why({ misfits })).toBeNull();
  const devices: PresetEntry["devices"] = ["instrument"];
  expect(why({ misfits, devices }, { host: "master", part: null })).toBe("音源のあるプリセット");
  expect(why({ misfits, devices }, { host: "return", part: "notes" })).toBe("音源のあるプリセット");
  expect(why({ misfits, devices }, { host: "track", part: "notes" })).toBe("音源のプリセット");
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

test("what fits comes first, in the order of the app, and only the user's own readable ones can be edited", () => {
  const rows = rowsOf([
    entry({ name: "Old", state: "unreadable" }),
    entry({ name: "factory:Dark" }),
    entry({ name: "Zed", seen: "z" }),
    entry({ name: "Ann", seen: "a" }),
    entry({ name: "Mute", state: "sound_missing", seen: "m" }),
    entry({ name: "Next", state: "newer" }),
  ]);
  expect(rows.map(({ name, factory, editable, height }) => [name, factory, editable, height])).toEqual([
    ["factory:Dark", true, false, 38],
    ["Zed", false, true, 38],
    ["Ann", false, true, 38],
    ["Old", false, false, 82],
    ["Mute", false, true, 82],
    ["Next", false, false, 82],
  ]);
});

/** 行と見出しを、並ぶ順に。 */
const listed = (entries: readonly PresetEntry[], place: Place, typed = "") =>
  presetRows(entries, typed, place).map((row) => ("heading" in row ? `# ${row.heading}` : row.name));

test("what does not go here is grouped under one reason each, behind what fits; what is broken comes last", () => {
  const parts: ("notes" | "instrument" | "audio")[] = ["notes", "instrument", "audio"];
  const whole = { misfits: [{ hosts: [], parts, rack: true, reason: "load it without --replaces-rack" }] };
  const entries = [
    entry({ name: "Broken", state: "unreadable", problem: "bad json" }),
    entry({ name: "Song", kind: "chain", devices: ["instrument", "eq"], ...whole }),
    entry({ name: "Dirt", kind: "rack", devices: ["drive"], misfits: [{ hosts: [], parts, reason: "a rack" }] }),
    entry({ name: "Drop", kind: "chain", devices: ["instrument"], ...whole }),
    entry({ name: "Warm", misfits: [{ hosts: [], parts: [], rack: true, reason: "not a rack" }] }),
  ];
  const broken = ["# どこでも使えない", "Broken"];
  const chains = ["# ここでは使えない: チェーン全体のプリセット", "Song", "Drop"];
  expect(listed(entries, { host: "track", part: "rack" })).toEqual([
    "Dirt",
    ...chains,
    "# ここでは使えない: デバイス 1 つのプリセット",
    "Warm",
    ...broken,
  ]);
  const racks = ["# ここでは使えない: ラックのプリセット", "Dirt"];
  expect(listed(entries, { host: "track", part: "audio" })).toEqual(["Warm", ...chains, ...racks, ...broken]);
  expect(listed(entries, { host: "track", part: "audio" }, "so")).toEqual([chains[0], "Song"]);
  expect(listed(entries, CHAIN)).toEqual(["Song", "Dirt", "Drop", "Warm", ...broken]);
});

const EVERYWHERE: readonly Place[] = (["track", "audio", "return", "group", "master"] as const).flatMap((host) =>
  ([null, "notes", "instrument", "audio", "rack", "end"] as const).map((part) => ({ host, part })),
);
/** 本物のアプリが並べたもの (crates/aoto-harness/tests/gui_dialogs/presets.rs)。 */
const REAL: readonly PresetEntry[] = Object.values<DocumentScript>(DIALOG_SCRIPTS)
  .flatMap(({ steps }) => steps.flatMap((step) => ("view" in step ? [step.view] : [])))
  .flatMap(({ presets }) => presets?.presets ?? []);

/** 呼び名と、それが代わりに言う、アプリの本当のわけの頭 (crates/aoto-app/src/presets.rs の `Misfit`)。 */
const MEANS = [
  ["音源のあるプリセット", "it has an instrument"],
  ["チェーン全体のプリセット", "a chain preset replaces"],
  ["チェーン全体のプリセット", "only the preset of a rack"],
  ["ラックのプリセット", "it is a rack"],
  ["デバイス 1 つのプリセット", "only the preset of a rack"],
  ["エフェクトのプリセット", "it goes to another part"],
] as const;

/** `own` を `place` で呼ぶ言葉と、それがアプリの本当のわけのどれを言うか。当てられるなら、空。 */
function meaning(own: PresetEntry, place: Place): { words: string; meant: number }[] {
  const words = why(own, place);
  if (words === null || own.state !== "ready") return [];
  const texts = (own.misfits ?? []).map(({ reason }) => reason);
  const meant = MEANS.filter(([shown, text]) => shown === words && texts.some((reason) => reason.startsWith(text)));
  return [{ words, meant: meant.length }];
}

test("the words for a group say what the app meant, for every real preset in every place", () => {
  const met = REAL.flatMap((own) => EVERYWHERE.flatMap((place) => meaning(own, place)));
  expect(met.filter(({ meant }) => meant === 0)).toEqual([]);
  expect(new Set(met.map(({ words }) => words))).toEqual(new Set(MEANS.map(([words]) => words)));
});

const strange = (change: Partial<PresetEntry>, host: Place["host"]) =>
  why({ misfits: [{ hosts: [host], parts: [], reason: "no place" }], ...change }, { host, part: null });

test("what has no place in a kind of chain is named by what it holds", () => {
  expect(strange({ kind: "chain", devices: ["eq"] }, "track")).toBe("音源のないチェーンのプリセット");
  expect(strange({ kind: "chain", devices: ["eq"] }, "master")).toBe("LFO のあるプリセット");
  expect(strange({ kind: "rack", devices: ["eq"] }, "master")).toBe("LFO のあるプリセット");
  expect(strange({ kind: "chain", devices: ["chord", "instrument"] }, "master")).toBe("音源のあるプリセット");
  expect(strange({ devices: ["chord"] }, "return")).toBe("ノートのデバイスのプリセット");
});

const found = (typed: string) =>
  rowsOf([entry({ name: "factory:Deep" }), entry({ name: "Cafe\u0301" })], typed).map(({ name }) => name);

test("the search looks at the name that is shown, in any case and in any form of the letters", () => {
  expect(found(" DEE ")).toEqual(["factory:Deep"]);
  expect(found("caf\u00E9")).toEqual(["Cafe\u0301"]);
  expect(found("factory")).toEqual([]);
  expect(found("")).toHaveLength(2);
});

test("the words of a row and of the place", () => {
  expect(rowsOf([entry({ name: "factory:Deep  Kick" })])[0]?.label).toBe("Deep:空白×2:Kick");
  expect(contentsOf(entry({ kind: "chain", devices: ["instrument", "eq"], sound: "sound-1.wav" }))).toBe(
    "チェーン · Source, EQ · sound-1.wav",
  );
  expect(contentsOf(entry({ devices: ["instrument"], pads: 16 }))).toBe("デバイス · パッド 16 · Source");
  expect(contentsOf(entry())).toBe("デバイス · Filter");
  expect(contentsOf(entry({ kind: "chain", devices: ["drive", "eq"], racks: 2 }))).toBe(
    "チェーン · ラック 2 · Drive, EQ",
  );
  expect(contentsOf(entry({ kind: "chain", devices: [] }))).toBe("チェーン · デバイスなし");
  // ラックのプリセットは、いつもラック 1 つなので、数は言わない。
  expect(contentsOf(entry({ kind: "rack", devices: ["drive", "eq"], racks: 1 }))).toBe("ラック · Drive, EQ");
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
