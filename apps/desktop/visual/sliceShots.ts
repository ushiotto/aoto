// オーディオクリップを、ドラムのパッドに切り分ける段を撮る状態。台本は visual/scripts/dialogs.ts。
import type { Shot } from "./shots";

const slot = { right: 6, down: 0 };
const PARTS = ".slice-bar :is(button, select)";

export const SLICE_SHOTS: Shot[] = [
  {
    name: "clip-slice",
    shows: "オーディオクリップを切り分ける段: 打音の頭に引いた切れ目。いつも切れるところ 2 つと、選んだ切れ目と、枚数",
    script: "demo",
    dialogs: { script: "slices", presses: ["スライス"], slot, shows: null },
    marker: 2,
    seen: { ".wave-plot": 1, ".marker-strip": 1, ".marker.chosen": 1, [PARTS]: 9 },
  },
  {
    name: "clip-slice-many",
    shows: "切れ目が多すぎる: 線はすべて引かれ、切り分けるボタンは押せず、何本消せばよいかを言う",
    script: "demo",
    dialogs: {
      script: "slices_many",
      presses: ["スライス", { list: "拍ごとに切る間隔", option: "4 拍" }],
      slot,
      shows: null,
    },
    marker: 2,
    seen: { ".wave-plot": 1, ".slice-bar .error": 2, [PARTS]: 9 },
  },
  {
    name: "clip-sliced",
    shows: "切り分けたあと: 新しいドラムのトラックと、2 重に聞こえるもとのトラックをミュートするボタン",
    script: "demo",
    dialogs: { script: "slices", presses: ["スライス", "切り分ける"], slot, shows: null },
    seen: { ".export-news [data-operation=slice_mute]": 1 },
  },
];
