// 機能地図 (docs/feature-map.md) の調査のすべてと、その 1 組の調べ方。
import type { Page } from "@playwright/test";
import type { Row } from "./featureMap";
import { overlaySurveys } from "./mapOverlays";
import { markSurveys } from "./mapMarks";
import type { Part, Plan, Slice, Survey } from "./mapParts";
import { panelSurveys } from "./mapPanels";
import { recordingSurveys } from "./mapRecording";
import { sessionSurveys } from "./mapSession";
import {
  chainSurveys,
  clipSurveys,
  routingSurveys,
  samplerSurveys,
  rackSurveys,
  synthSurvey,
  trackSurvey,
} from "./mapRacks";
import { SCRIPTS } from "./scripts/index";

/** 機能地図用の台本 (`map_*`) は、名前が `<track>` などになっていて、そのまま表に出る。表は、この順に並ぶ。 */
export const SURVEYS: readonly Survey[] = [
  ...sessionSurveys("stopped", SCRIPTS.map_stopped),
  ...sessionSurveys("playing", SCRIPTS.map_playing),
  ...sessionSurveys("stopping", SCRIPTS.map_stopping),
  ...panelSurveys(SCRIPTS.map_stopped),
  ...chainSurveys(SCRIPTS.map_stopped),
  ...rackSurveys(SCRIPTS.map_racks),
  ...samplerSurveys(SCRIPTS.map_stopped),
  synthSurvey("fm", SCRIPTS.map_fm),
  synthSurvey("wavetable", SCRIPTS.map_wavetable),
  synthSurvey("analog", SCRIPTS.map_analog),
  ...clipSurveys(SCRIPTS.map_stopped),
  ...recordingSurveys(SCRIPTS.map_stopped),
  ...routingSurveys(SCRIPTS.map_routing),
  trackSurvey(SCRIPTS.map_routing),
  ...overlaySurveys(SCRIPTS.map_stopped),
  ...markSurveys(SCRIPTS.map_stopped),
];

/** 1 組を調べる。 */
export async function surveySlice(page: Page, run: Plan["run"], slice: Slice): Promise<Part> {
  const survey = SURVEYS.find(({ id }) => id === slice.survey);
  if (survey === undefined) throw new Error(`機能地図の調査 ${slice.survey} がありません。`);
  const items = await survey.items(page);
  if (items.length !== slice.of) {
    throw new Error(
      `${slice.survey}: 計画を立てたときは部品が ${slice.of} 個でしたが、いまは ${items.length} 個です。画面が、開くたびに違うものを出しています。`,
    );
  }
  const rows: Row[] = [];
  const mine = items.slice(slice.from, slice.to);
  for (const item of mine) rows.push(...(await item()));
  return { run, slice, surveyed: mine.length, rows };
}
