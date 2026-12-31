// 機能地図 (docs/feature-map.md) の、値を時間で動かすものの行: エンベロープの線、上書き、ワープの段、切り分ける段、音から表を切る欄、LFO の段、曲の画面。
import { cutSurveys } from "./mapCut";
import { byHandSurvey, laneSurveys, songLineSurvey } from "./mapLane";
import { lfoSurveys } from "./mapLfo";
import type { Survey } from "./mapParts";
import { sliceSurveys } from "./mapSlice";
import { songSurveys } from "./mapSong";
import { warpSurveys } from "./mapWarp";
import { SCRIPTS } from "./scripts/index";

export const moveSurveys = (): Survey[] => [
  ...laneSurveys(SCRIPTS.map_envelope),
  byHandSurvey(SCRIPTS.map_by_hand),
  ...warpSurveys(SCRIPTS.map_stopped),
  ...sliceSurveys(SCRIPTS.map_stopped),
  ...cutSurveys(SCRIPTS.map_stopped),
  ...lfoSurveys(SCRIPTS.map_lfo),
  // 起動したクリップが鳴っている: トラックを曲に戻すボタンが出る。
  ...songSurveys(SCRIPTS.map_playing, SCRIPTS.song, SCRIPTS.song_long),
  songLineSurvey(SCRIPTS.map_song_line),
];
