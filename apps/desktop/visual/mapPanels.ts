// 機能地図 (docs/feature-map.md) の、開いたときだけ出る欄の行: メトロノームの設定、MIDI の入力と割り当て、フォローアクション、音を探す欄、ドラムのパッド。
import { moveSurveys } from "./mapMoves";
import { beforeQuantize } from "./mapNotes";
import { padSurveys } from "./mapPads";
import { LEARN, panelSurvey } from "./mapPanel";
import type { Survey } from "./mapParts";
import {
  CLICK_PANEL,
  CLICK_SETTINGS,
  CLIP,
  FOLLOW,
  FOLLOW_PANEL,
  INPUT_PANEL,
  MAP_PANEL,
  MIDI_PANEL,
  PREFERENCES,
  PUNCH,
  PUNCH_PANEL,
  QUANTIZE,
  QUANTIZE_PANEL,
  SCENE_FOLLOW_PANEL,
} from "./mapSession";
import { soundSurveys } from "./mapSounds";
import { SCRIPTS } from "./scripts";
import type { Script } from "./stage";

/** 開いたときだけ出る欄: メトロノームの設定、クリップのフォローアクションとエンベロープ、ワープの段、音を探す欄、曲の画面。 */
export const panelSurveys = (state: Script): Survey[] => [
  panelSurvey("click-panel", state, CLICK_PANEL, [CLICK_SETTINGS]),
  panelSurvey("midi-inputs", state, MIDI_PANEL, [PREFERENCES, "MIDI"]),
  panelSurvey("mappings", state, MAP_PANEL, [PREFERENCES, "Map"]),
  panelSurvey("mapping-learn", state, MAP_PANEL, [PREFERENCES, "Map", LEARN]),
  panelSurvey("punch-panel", state, PUNCH_PANEL, [PUNCH]),
  panelSurvey("input-panel", state, INPUT_PANEL, [PREFERENCES, "Input"], { audio: "input" }),
  panelSurvey("follow-panel", state, FOLLOW_PANEL, [CLIP, FOLLOW]),
  panelSurvey("scene-follow-panel", SCRIPTS.scene_follow, SCENE_FOLLOW_PANEL, ["Drop のフォローアクション"]),
  panelSurvey("quantize-panel", state, QUANTIZE_PANEL, [CLIP, QUANTIZE], { before: beforeQuantize }),
  ...moveSurveys(),
  ...soundSurveys(state),
  ...padSurveys(state),
];
