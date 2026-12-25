// 機能地図の調査の計画と、組ごとの結果の置き場所 (visual/test-results/map)。Playwright が実行のたびに空にし、CI の artifact に入る。
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Row } from "./featureMap";
import type { Part, Plan, Slice } from "./mapParts";

const DIR = join(import.meta.dirname, "test-results/map");
const PARTS = join(DIR, "parts");
const PLAN = join(DIR, "plan.json");
/** この実行の名前。計画を立てた mapPlan.ts が決め、Playwright のワーカーに引き継がれる。 */
const RUN = "AOTO_MAP_RUN";

type Fields = Record<string, unknown>;
const isFields = (value: unknown): value is Fields => typeof value === "object" && value !== null;
const isRow = (value: unknown): value is Row =>
  isFields(value) &&
  [value["component"], value["role"], value["name"], value["gesture"]].every((cell) => typeof cell === "string") &&
  Array.isArray(value["sends"]) &&
  value["sends"].every((sent) => typeof sent === "string");
const isSlice = (value: unknown): value is Slice =>
  isFields(value) &&
  [value["id"], value["survey"]].every((name) => typeof name === "string") &&
  [value["from"], value["to"], value["of"]].every((count) => typeof count === "number");
const isPlan = (value: unknown): value is Plan =>
  isFields(value) &&
  typeof value["run"] === "string" &&
  Array.isArray(value["slices"]) &&
  value["slices"].every((slice) => isSlice(slice));
const isPart = (value: unknown): value is Part =>
  isFields(value) &&
  typeof value["run"] === "string" &&
  isSlice(value["slice"]) &&
  typeof value["surveyed"] === "number" &&
  Array.isArray(value["rows"]) &&
  value["rows"].every((row) => isRow(row));

function read<Found>(path: string, is: (value: unknown) => value is Found): Found {
  const value: unknown = JSON.parse(readFileSync(path, "utf8"));
  if (!is(value))
    throw new Error(`${path} の中身が壊れています。scripts/check.sh visual で、全部を調べ直してください。`);
  return value;
}

export function savePlan(plan: Plan) {
  mkdirSync(PARTS, { recursive: true });
  writeFileSync(PLAN, JSON.stringify(plan));
  process.env[RUN] = plan.run;
}

/** この実行の計画。まだ立てていない (`--list`) か、立てられなかったら undefined。 */
export function loadPlan(): Plan | undefined {
  const run = process.env[RUN];
  return run === undefined ? undefined : read(PLAN, isPlan);
}

/** 1 組の結果を書く。やり直し (retry) は、前の結果を置き換える。 */
export function savePart(part: Part) {
  writeFileSync(join(PARTS, `${part.slice.id}.json`), JSON.stringify(part));
}

export const loadParts = (): Part[] => readdirSync(PARTS).map((file) => read(join(PARTS, file), isPart));
