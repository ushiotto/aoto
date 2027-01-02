// 偽の API (visual/fakeApi.ts) のうち、線が動かしている値と、録っている演奏の知らせ。台本にある中身を、画面が頼んだときに届ける。
import type * as Api from "../src/api";
import type { Moving, Stage } from "./stage";

let hearMoving: Parameters<typeof Api.onMoving>[0] = () => {};
/** 並びの番号。届けるたびに、新しい並びとして送る。 */
let list = 0;

const NOTHING: Moving = { targets: [], values: [] };

export function tellMoving({ view, moving = NOTHING }: Stage) {
  list += 1;
  hearMoving({ document: view.document, list, ...moving });
}

const movings: Pick<typeof Api, "onMoving" | "wantMoving"> = {
  onMoving(handler) {
    hearMoving = handler;
    return Promise.resolve(() => {});
  },
  wantMoving() {
    if (window.aotoStage) tellMoving(window.aotoStage);
    return Promise.resolve();
  },
};

let hear: Parameters<typeof Api.onPerformanceChanged>[0] = () => {};

export const performances: Pick<typeof Api, "onPerformanceChanged" | "onOverdubChanged" | "wantPerformance"> &
  typeof movings = {
  ...movings,
  onPerformanceChanged(handler) {
    hear = handler;
    return Promise.resolve(() => {});
  },
  // 重ねて録っているノートの絵は、撮らない (単体テストで見る)。
  onOverdubChanged: () => Promise.resolve(() => {}),
  wantPerformance() {
    const change = window.aotoStage?.performed;
    if (change) hear(change);
    return Promise.resolve();
  },
};
