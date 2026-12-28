// 機能地図 (docs/feature-map.md) の、開いたときだけ出る欄の行: メトロノームの設定、MIDI の入力と割り当て、フォローアクション、音を探す欄。
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import { moveSurveys } from "./mapMoves";
import { keyRows, type Act } from "./mapKeys";
import { beforeQuantize } from "./mapNotes";
import { SLICE, type Survey } from "./mapParts";
import {
  CLICK_PANEL,
  CLICK_SETTINGS,
  CLIP,
  FOLLOW,
  FOLLOW_PANEL,
  gesturesOf,
  INPUT_PANEL,
  MAP_PANEL,
  MIDI_PANEL,
  PREFERENCES,
  PUNCH,
  PUNCH_PANEL,
  QUANTIZE,
  QUANTIZE_PANEL,
  SONG,
} from "./mapSession";
import { soundSurveys } from "./mapSounds";
import type { Script } from "./stage";

const LEARN = "割り当てる";
/** 割り当て 1 つの部品の名前の頭 (`ch1 CC10 · KEYS → 01 Bass · パン `)。 */
const MAPPING_NAME = /^ch\d+ .* → .* (?=の(?:左端|右端|向き|割り当て))/u;

/** `buttons` を順に押して出る欄 `panel` の、中の部品を 1 つずつ。 */
const panelSurvey = (
  id: string,
  state: Script,
  panel: string,
  buttons: readonly string[],
  { before, ...options }: Parameters<typeof open>[2] & { before?: Act } = {},
): Survey => ({
  id,
  size: SLICE,
  items: async (page) => {
    await open(page, state, { lenient: true, ...options });
    for (const name of buttons) await page.getByRole("button", { name, exact: true }).click();
    await before?.(page);
    const controls = page.locator(panel).locator(CONTROLS);
    return Array.from({ length: await controls.count() }, (_, index) => async () => {
      // 「割り当てる」を押したままだと、部品が 1 つ増え、ほかの部品を押しても選ぶだけになる。数えたときの状態に戻す。
      const learning = (await page.locator("body.mapping").count()) > 0;
      if (learning !== buttons.includes(LEARN)) await page.getByRole("button", { name: LEARN, exact: true }).click();
      const element = controls.nth(index);
      const described = await describeControl(element);
      const control = { ...described, name: described.name.replace(MAPPING_NAME, "<mapping> ") };
      const rows: Row[] = [];
      for (const { gesture, act } of await gesturesOf(element, control.role)) {
        await takeReceived(page);
        await act(page);
        rows.push({ ...control, gesture, sends: sendsOf(await takeReceived(page)) });
      }
      return rows;
    });
  },
});

/** 曲の画面の中だけで効くキー。 */
const songKeySurvey = (state: Script): Survey => ({
  id: "song-keys",
  size: SLICE,
  items: async (page) => {
    await open(page, state, { lenient: true });
    await page.getByRole("button", { name: "Song", exact: true }).click();
    return keyRows("song").map(({ act, ...row }) => async () => {
      await takeReceived(page);
      await act(page);
      return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
    });
  },
});

/** 開いたときだけ出る欄: メトロノームの設定、クリップのフォローアクションとエンベロープ、ワープの段、音を探す欄、曲の画面。 */
export const panelSurveys = (state: Script): Survey[] => [
  panelSurvey("click-panel", state, CLICK_PANEL, [CLICK_SETTINGS]),
  panelSurvey("midi-inputs", state, MIDI_PANEL, [PREFERENCES, "MIDI"]),
  panelSurvey("mappings", state, MAP_PANEL, [PREFERENCES, "Map"]),
  panelSurvey("mapping-learn", state, MAP_PANEL, [PREFERENCES, "Map", LEARN]),
  panelSurvey("punch-panel", state, PUNCH_PANEL, [PUNCH]),
  panelSurvey("input-panel", state, INPUT_PANEL, [PREFERENCES, "Input"], { audio: "input" }),
  panelSurvey("follow-panel", state, FOLLOW_PANEL, [CLIP, FOLLOW]),
  panelSurvey("quantize-panel", state, QUANTIZE_PANEL, [CLIP, QUANTIZE], { before: beforeQuantize }),
  panelSurvey("song", state, SONG, ["Song"]),
  songKeySurvey(state),
  ...moveSurveys(),
  ...soundSurveys(state),
];
