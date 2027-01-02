// クリップの欄の、開いたときだけ出るもの (フォローアクションとエンベロープ) を撮る状態。一覧 (visual/shots.ts) に並ぶ。
import { NOTE_SHOTS } from "./noteShots";
import type { Shot } from "./shots";

const FOLLOW_SHOT: Shot = {
  name: "follow",
  shows:
    "フォローアクション: 起動した Bass の 2 つめから 3 つめへ移って鳴っている。欄を開いてあり、スロットに印が出ている",
  script: "follow",
  clicks: ["Bass シーン2 Reese A"],
  last: "フォローアクション",
};

const SCENE_FOLLOW_SHOT: Shot = {
  name: "scene-follow",
  shows:
    "行のフォローアクション: 起動した Build から Drop へ移って鳴っていて、Break が小節の頭を待っている。Build の欄をマス目の下に開いてある",
  script: "scene_follow",
  clicks: ["Build", "Break"],
  last: "Build のフォローアクション",
  seen: { ".scene-follow-panel": 1, ".row-playing": 1, ".row-queued": 1 },
};

/** 最小の窓でも、線の絵と道具の帯が、スクロールしないで全体が見える。 */
const LANE = { ".lane-plot": 1, ".lane-tools": 1, ".lane-pick": 1 };

export const CLIP_SHOTS: Shot[] = [
  ...NOTE_SHOTS,
  FOLLOW_SHOT,
  SCENE_FOLLOW_SHOT,
  {
    name: "envelope",
    shows:
      "クリップのエンベロープ: Cutoff の線と段と、曲がった線。曲がった線のはじめの点 (5 つめ) を選んであり、曲がりのボタンが出ている。2 点はクリップの終わりより後ろにある",
    script: "envelope",
    clicks: ["Bass シーン2 Reese A"],
    lane: { target: "4 Filter Cutoff", point: 5 },
    seen: { ...LANE, ".roll-bar button": 8, ".lane-tools button": 6 },
  },
  {
    name: "envelope-driven",
    shows:
      "鳴っているクリップのエンベロープが動かしているつまみに、印が出ている: 塗りと数は、いま鳴っている値、□ は、しまってある値",
    script: "envelope",
    clicks: ["Bass シーン2 Reese A"],
    chain: { track: "Bass", device: "4 Filter" },
    lane: { target: "Bass パン" },
    seen: { ".dial .driven": 1, ".dial .stored-mark": 1, ".lane-plot": 1 },
  },
  {
    name: "envelope-by-hand",
    shows:
      "エンベロープの動かしていた音量を、手で動かした (パンは、まだ線が動かしている): 上書きの印と、線に戻すボタン (値 1 つと、帯の端のすべて)",
    script: "envelope_by_hand",
    clicks: ["Bass シーン2 Reese A", "Bass の音量を下げる"],
    lane: { target: "Bass 音量" },
    seen: { ".mixer .by-hand": 1, ".transport .by-hand": 1, ".lane-tools .by-hand": 1 },
  },
  {
    name: "envelope-writing",
    shows:
      "つまみの動きを、鳴っているクリップに書くことにした (帯の端の Write)。手で上書きした値もあり、帯は、いちばん混んでいる",
    script: "envelope_writing",
    clicks: ["Bass シーン2 Reese A", "Bass の音量を下げる", "つまみの動きを書く"],
    seen: { ".transport .writing": 1, ".transport .by-hand": 1 },
  },
  {
    name: "envelope-audio",
    shows: "オーディオクリップの、まだ線のない音量: つまみの値が点線で出ている。横は、波形ではなくクリップの拍",
    script: "demo",
    dialogs: { script: "clips", presses: [], slot: { right: 6, down: 0 }, shows: null },
    lane: { target: "音量" },
    seen: { ...LANE, ".lane-rest": 1 },
  },
];
