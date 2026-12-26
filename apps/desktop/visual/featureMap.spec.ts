// 機能地図 (docs/feature-map.md) を、動いている画面から作る。
// 部品を調べるのは mapSurvey.spec.ts (先に終わる。playwright.config.ts の dependencies)。ここでは、その結果を組み立てて比べる。
import { readFileSync, writeFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { FEATURE_MAP } from "./featureMap";
import { assembleMap } from "./mapParts";
import { regionsOf } from "./mapRegions";
import { loadParts, loadPlan } from "./mapStore";
import { SCRIPTS } from "./scripts/index";

test("docs/feature-map.md lists every control of the running GUI and what it sends", async ({ page }, testInfo) => {
  const plan = loadPlan();
  if (plan === undefined) throw new Error("機能地図の調査の計画がありません (visual/mapPlan.ts)。");
  const actual = assembleMap(plan, await regionsOf(page, SCRIPTS.map_stopped), loadParts());

  if (testInfo.config.updateSnapshots === "all" || testInfo.config.updateSnapshots === "changed") {
    // 同じ中身なら書かない: 画面を撮る検査 (tour) が、同時に読んでいることがある。
    if (readFileSync(FEATURE_MAP, "utf8") !== actual) writeFileSync(FEATURE_MAP, actual);
    return;
  }
  expect(
    actual,
    "docs/feature-map.md が、動いている画面と違います。画面の部品を足した・消した・名前を変えたなら、scripts/update-visual.sh で作り直し、差分をコミットしてください (手で書き換えない)。",
  ).toBe(readFileSync(FEATURE_MAP, "utf8"));
});
