// 値を送る部品のすべてが、鳴っている値を見せるか、見せないわけを持つ。部品と送るものは、機能地図 (docs/feature-map.md) から読む。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

const MAP = readFileSync(join(import.meta.dirname, "../../../../docs/feature-map.md"), "utf8");
/** 線で動かせる値を送る依頼。 */
const SENDS = ["device_set_param", "track_set_mix", "send_set", "master_set_volume", "macro_set"];

/** 鳴っている値を見せる部品。見せていることは、heardFields.test.tsx が、値の 1 つずつで確かめる。 */
const HEARD = [
  "HeardStepper › Stepper",
  "ParamDial › Knob",
  "Selector › Choice",
  "Selector › Switch",
  "Stepper › Choice",
];
/** 見せない部品と、そのわけ。 */
const OTHERS: Readonly<Record<string, string>> = {
  "AddSend › RouteSelect": "まだない送りを足す: 値を見せない",
  "EqGraph › Handle": "曲線ごと、鳴っている値で描く (appMovedEq.test.tsx)",
  "StripTop › Choice": "音源の種類: 線を持てない",
  "WavePlot › WaveGrip": "音の中の場所: 線を持てない",
  "(ウィンドウ全体)": "フォーカスのあるつまみのキー",
};

const rows = MAP.split("\n").flatMap((line) => {
  const [, component = "", , , , commands = ""] = line.split("|").map((cell) => cell.trim());
  return SENDS.some((name) => commands.includes(`\`${name}\``)) ? [component.split(" › ").slice(-2).join(" › ")] : [];
});

test("every part that sends a value shows the heard one, or says why not", () => {
  const met = new Set(rows);
  const known = [...HEARD, ...Object.keys(OTHERS)];
  expect(
    Array.from(met).filter((part) => !known.includes(part)),
    "線で動かせる値を送る部品が増えました。useShownValue か useHeardKind で鳴っている値を見せて HEARD に足すか、見せないわけを OTHERS に書いてください。",
  ).toEqual([]);
  expect(
    known.filter((part) => !met.has(part)),
    "もう機能地図にない部品です。HEARD か OTHERS から消してください。",
  ).toEqual([]);
});
