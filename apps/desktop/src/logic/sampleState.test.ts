import { expect, test } from "vitest";
import type { SampleStatus } from "../types";
import { sampleNote, stateOf } from "./sampleState";

const note = (state: SampleStatus, broken = 0) =>
  sampleNote(
    { samples: [{ asset: 40, state, bytes: 3 * 1024 * 1024, form: "sound" as const, broken_samples: broken }] },
    40,
  );

test("a sound that plays needs no words, unless some of its samples were not numbers", () => {
  expect(note("ready")).toBeNull();
  expect(note("ready", 3)?.text).toContain("3 サンプル");
  expect(note("ready", 3)?.stuck).toBe(false);
});

test("waiting states ask nothing of the user, the others say what can be done", () => {
  const all: SampleStatus[] = [
    "loading",
    "streamed",
    "waiting",
    "missing",
    "damaged",
    "unreadable",
    "over_budget",
    "no_memory",
  ];
  expect(all.map((state) => [state, note(state)?.stuck, note(state)?.remedies.join(" ")])).toEqual([
    ["loading", false, ""],
    ["streamed", false, ""],
    ["waiting", false, ""],
    ["missing", true, "locate list"],
    ["damaged", true, "locate verify"],
    ["unreadable", true, "verify locate"],
    ["over_budget", true, "choose"],
    ["no_memory", true, "verify choose"],
  ]);
  expect(new Set(all.map((state) => note(state)?.text)).size).toBe(all.length);
  expect(note("over_budget")?.text).toContain("3.0 MiB");
});

test("a sound the app says nothing about has no note", () => {
  expect(sampleNote({}, 40)).toBeNull();
  expect(sampleNote({ samples: [] }, 40)).toBeNull();
  expect(
    stateOf({ samples: [{ asset: 41, state: "ready", bytes: 1, form: "sound" as const, broken_samples: 0 }] }, 40),
  ).toBeUndefined();
});
