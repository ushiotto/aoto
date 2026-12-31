import { expect, test } from "vitest";
import { bus, track, project, view } from "../test/fixtures";
import type { RefusedRoutes } from "../types";
import { addRefusal, keyTargets, outputTargets, sendTargets, targetText } from "./routeTargets";
import { setKey } from "./routing";

const send = (to: number, level_db = 0, pre = false) => ({ to, level_db, pre });
/** Kick → Drums → Mix、Bass → マスター。Kick は Room と Hall へ、Room は Hall へ送る。 */
const kick = track({ id: 10, name: "Kick", output: 30, sends: [send(20, -6), send(21, -12.5, true)] });
const bass = track({ id: 11, name: "Bass" });
const room = bus("return", { id: 20, name: "Room", sends: [send(21, 3)] });
const hall = bus("return", { id: 21, name: "Hall" });
const drums = bus("group", { id: 30, name: "Drums", output: 31 });
const mix = bus("group", { id: 31, name: "Mix" });
const tracks = [kick, bass, room, hall, drums, mix];
const song = project({ tracks });

const LOOP = "の音が、自分に戻ってきます。出力・センド・コンプレッサーの鍵は、輪にできません";

test("what cannot be added now says why", () => {
  const full = view({
    refused_adds: [
      { role: "return", reason: "at most 12", why: { name: "routing", of: { name: "too_many_returns" } } },
    ],
  });
  expect([addRefusal(full, "return"), addRefusal(full, "group"), addRefusal(view(), "return")]).toEqual([
    "リターンは 12 本までです",
    null,
    null,
  ]);
});

test("the targets are the groups and the returns; what cannot be chosen says why", () => {
  const refused_routes: RefusedRoutes[] = [
    {
      track: 31,
      outputs: [{ reason: "a loop", why: { name: "routing", of: { name: "loop", of: 31 } }, to: [30, 31] }],
      sends: [],
    },
    {
      track: 20,
      outputs: [{ reason: "never", why: { name: "routing", of: { name: "return_into_group" } }, to: [30, 31] }],
      sends: [{ reason: "itself", why: { name: "routing", of: { name: "loop", of: 20 } }, to: [20] }],
    },
  ];
  const shown = view({ project: song, refused_routes });
  expect(outputTargets(shown, bass)).toEqual([
    { id: 30, label: "05 Drums", refused: null },
    { id: 31, label: "06 Mix", refused: null },
  ]);
  expect(outputTargets(shown, mix).map((target) => targetText(target))).toEqual([
    `05 Drums — 「Mix」${LOOP}`,
    `06 Mix — 「Mix」${LOOP}`,
  ]);
  // 送っている先は、もう選択肢に出ない。
  expect(sendTargets(shown, room).map((target) => targetText(target))).toEqual([`03 Room — 「Room」${LOOP}`]);
  expect(sendTargets(shown, bass).map((target) => targetText(target))).toEqual(["03 Room", "04 Hall"]);
  expect(sendTargets(shown, kick)).toEqual([]);
  // 断られるものが無いプロジェクトでは、項目ごと無い。
  expect(outputTargets(view({ project: song }), mix).every(({ refused }) => refused === null)).toBe(true);
});

test("a key is any other strip, by its ID; what cannot be a key says why", () => {
  const shown = view({
    project: song,
    refused_keys: [
      {
        device: 7,
        sources: [{ reason: "a loop", why: { name: "routing", of: { name: "loop", of: 11 } }, to: [30, 10] }],
      },
    ],
  });
  expect(keyTargets(shown, kick, 7).map((target) => targetText(target))).toEqual([
    "02 Bass",
    "03 Room",
    "04 Hall",
    `05 Drums — 「Bass」${LOOP}`,
    "06 Mix",
  ]);
  expect(keyTargets(shown, bass, 8).every(({ refused }) => refused === null)).toBe(true);
  const command = { type: "device_set_key", track: { id: 11 }, device: { id: 7 } };
  expect(setKey(11, 7, 10)).toEqual({ ...command, source: { id: 10 } });
  expect(setKey(11, 7, null)).toEqual({ ...command, source: null });
});
