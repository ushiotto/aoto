// 文字を打つ欄の一覧と、その開き方 (appTyped.test.tsx)。
import { fireEvent, screen } from "@testing-library/react";
import { down, settled, up } from "./chainHarness";
import { audioClip } from "./clipFixtures";
import { slot, song, warped } from "./clipHarness";
import { project, transport } from "./fixtures";
import { openLfos } from "./lfoScreens";
import { KICK_TRACK, RACK_SCREENS } from "./rackScreens";
import { change, openFlag, openTempo, press } from "./songSignature";
import { summaryOf } from "./summary";
import { BARS, TEMPO } from "./warpHarness";

const WARPED = song({ warp: warped() });
const { launch: _, ...PLACED } = summaryOf(audioClip({ id: 70 }));
const placements = [{ start: 0, end: 32, offset: 0, fade_in: 0, fade_out: 0, clip: PLACED }];
export const SONG = project({
  ...WARPED,
  signatures: [change(16, 3)],
  tempos: [{ at: 8, bpm: 90 }],
  tracks: [
    ...WARPED.tracks.map((track) => Object.assign({ ...track }, { song: { at: 1, list: placements } })),
    KICK_TRACK,
  ],
  mappings: [
    {
      id: 95,
      source: { input: null, channel: 1, control: { cc: 10 } },
      target: { type: "track_mix", track: 90, param: "pan" },
      range: { from: -1, to: 1 },
    },
  ],
  transport: transport({ loop: { enabled: true, start: 0, end: 8 }, punch: { enabled: true, start: 4, end: 8 } }),
});
const prefs = async (face: string) => {
  await press("音声の設定");
  await press(face);
};
export const openWarp = async () => {
  fireEvent.click(slot(1));
  await settled();
};
/** 曲の配置を押して開く。 */
const openPlaced = async () => {
  await press("Song");
  const [row = document.body] = screen.getAllByRole("list", { name: / の曲/u });
  down(row, 100);
  up(row, 100);
  await settled();
};
const openPads = () => press("Drums のデバイスチェーン");
const openMacros = RACK_SCREENS["the device chain with racks"] ?? settled;
/** 欄を使う部品と、開き方、欄の名前、断られる文字、いまの値。 */
export const FIELDS = [
  { file: "LoopControls", open: settled, name: "ループの始まり", typed: "9:1", shown: "1:1:000" },
  {
    file: "PunchControls",
    open: () => press("パンチの範囲"),
    name: "パンチの始まり",
    typed: "9:1",
    shown: "2:1:000",
  },
  { file: "SongSignaturePanel", open: () => openFlag(), name: "拍子の変わる位置", typed: "9:1", shown: "5:1:000" },
  { file: "SongTempoPanel", open: () => openTempo(), name: "ここからのテンポ", typed: "1000", shown: "90" },
  { file: "SongTempoPanel", open: () => openTempo(), name: "テンポの変わる位置", typed: "9:1", shown: "3:1:000" },
  { file: "MappingRange", open: () => prefs("Map"), name: /左端の値$/u, typed: "7", shown: "-1" },
  { file: "AudioInput", open: () => prefs("Input"), name: "録音のずらし (フレーム)", typed: "999999", shown: "0" },
  { file: "WarpTempo", open: openWarp, name: TEMPO, typed: "1000", shown: "120" },
  { file: "WarpBar", open: openWarp, name: BARS, typed: "9000", shown: "0.5" },
  { file: "PlaceOffset", open: openPlaced, name: "中身の始まり (拍)", typed: "200000000", shown: "0" },
  { file: "PlaceFades", open: openPlaced, name: "入りのフェード (拍)", typed: "33", shown: "0" },
  { file: "PlaceFades", open: openPlaced, name: "終わりのフェード (拍)", typed: "34", shown: "0" },
  { file: "LfoRow", open: openLfos, name: "LFO 2 の種", typed: "4294967295", shown: "7" },
  { file: "PadKeys", open: openPads, name: /C1 Kick のノート$/u, typed: "100", shown: "36" },
  { file: "PadKeys", open: openPads, name: /C1 Kick の強さの下限$/u, typed: "100", shown: "1" },
  { file: "PadKeys", open: openPads, name: /C1 Kick の名前$/u, typed: "Boom", shown: "Kick" },
  {
    file: "MacroTargets",
    open: openMacros,
    name: "Bass ラック 1 マクロ 1 が 100 % のときの 2 Drive Drive",
    typed: "99",
    shown: "24",
  },
] as const;

/** 打っても、アプリに何も送らない欄を持つ部品 (書き出しのダイアログ。appExport.test.tsx が確かめる)。 */
export const SENDS_NOTHING = ["ExportWhat", "NumberField"] as const;
