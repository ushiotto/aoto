// 偽の API (visual/fakeApi.ts) のうち、録っている演奏の知らせ。台本にある中身を、画面が頼んだときに届ける。
import type * as Api from "../src/api";

let hear: Parameters<typeof Api.onPerformanceChanged>[0] = () => {};

export const performances: Pick<typeof Api, "onPerformanceChanged" | "onOverdubChanged" | "wantPerformance"> = {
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
