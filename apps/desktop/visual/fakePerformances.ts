// 偽の API (visual/fakeApi.ts) のうち、録っている演奏の知らせ。台本にある中身を、画面が頼んだときに届ける。
import type * as Api from "../src/api";

let hear: Parameters<typeof Api.onPerformanceChanged>[0] = () => {};

export const performances: Pick<typeof Api, "onPerformanceChanged" | "wantPerformance"> = {
  onPerformanceChanged(handler) {
    hear = handler;
    return Promise.resolve(() => {});
  },
  wantPerformance() {
    const change = window.aotoStage?.performed;
    if (change) hear(change);
    return Promise.resolve();
  },
};
