import { expect, test } from "vitest";
import type { Instrument } from "../types";
import { rowsOf } from "./devices";

/** 音源が `source` のときに出る、値のつまみ。 */
const dialsOf = (source: Instrument) =>
  rowsOf({ kind: "instrument", instrument: source }).flatMap(({ numbers }) => numbers.map(({ param }) => param));

/** 音源が `source` のときに出る、選ぶもの。 */
const choicesFor = (source: Instrument) =>
  rowsOf({ kind: "instrument", instrument: source }).flatMap(({ choice }) => choice?.id ?? []);

test("the FM synth shows its own values and the amp envelope it shares with the sampler", () => {
  const amp = ["smp_attack_ms", "smp_decay_ms", "smp_sustain", "smp_release_ms", "smp_gain_db"];
  const own = ["fm_ratio", "fm_fine", "fm_index", "fm_attack_ms", "fm_decay_ms", "fm_sustain"];
  expect(new Set(dialsOf("fm"))).toEqual(new Set([...amp, ...own]));
  expect(choicesFor("fm")).toEqual(["instrument", "fm_shape"]);
  expect(dialsOf("sampler").filter((id) => id.startsWith("fm_"))).toEqual([]);
  expect(dialsOf("saw")).toEqual([]);
});

test("the depth of the FM synth and its envelope share a row", () => {
  const row = rowsOf({ kind: "instrument", instrument: "fm" }).find(({ key }) => key === "fm_index");
  expect(row?.numbers.map(({ caption }) => caption)).toEqual(["Index", "attack", "decay", "sustain"]);
});

test("the wavetable synth shows its own values, its sweep beside the position and the envelope below", () => {
  expect(choicesFor("wavetable")).toEqual(["instrument", "wt_table"]);
  const own = dialsOf("wavetable").filter((id) => !id.startsWith("smp_"));
  expect(new Set(own)).toEqual(
    new Set(["wt_position", "wt_warp", "wt_amount", "wt_attack_ms", "wt_decay_ms", "wt_sustain"]),
  );
  expect(dialsOf("wavetable").filter((id) => id.startsWith("smp_"))).toEqual(
    dialsOf("fm").filter((id) => id.startsWith("smp_")),
  );
  const rows = rowsOf({ kind: "instrument", instrument: "wavetable" });
  const at = rows.findIndex(({ key }) => key === "wt_position");
  // 5 つを 1 行に並べると、値が読めない。
  expect(rows.slice(at, at + 2).map(({ numbers }) => numbers.map(({ caption }) => caption))).toEqual([
    ["Position", "sweep"],
    ["attack", "decay", "sustain"],
  ]);
});

test("the analog synth shows its own values, its sweep beside the cutoff and the envelope below", () => {
  expect(choicesFor("analog")).toEqual(["instrument", "an_wave1", "an_wave2", "an_filter"]);
  const own = dialsOf("analog").filter((id) => id.startsWith("an_"));
  expect(own).toHaveLength(14);
  expect(dialsOf("analog").filter((id) => !id.startsWith("an_"))).toEqual(
    dialsOf("fm").filter((id) => id.startsWith("smp_")),
  );
  const rows = rowsOf({ kind: "instrument", instrument: "analog" });
  const at = rows.findIndex(({ key }) => key === "an_cutoff_hz");
  expect(rows.slice(at, at + 2).map(({ numbers }) => numbers.map(({ caption }) => caption))).toEqual([
    ["Cutoff", "sweep"],
    ["attack", "decay", "sustain"],
  ]);
});
