// 偽の API (visual/fakeApi.ts) のうち、アプリのほうから来る知らせ。撮影では、メーターと、進んでいる仕事と、線や演奏のほかは来ない。
import type * as Api from "../src/api";
import type { Meter, Meters } from "../src/types";
import { performances, tellMoving } from "./fakePerformances";
import type { Stage } from "./stage";

const SILENCE: Meter = { peak_db: [null, null], rms_db: [null, null], samples_over_0db: 0, samples_not_finite: 0 };

/** 何かが鳴っていれば、台本のメーター (エンジンが測ったもの)。止まっていれば無音。録音の入力は、別に測る。 */
function metersNow(current: Stage): Meters {
  const sounding = (current.view.playhead.slots ?? []).length > 0;
  return {
    ...(sounding ? current.meters : { tracks: [], master: SILENCE, reductions: [] }),
    ...(current.input && { input: current.input }),
  };
}

/** 画面のメーターへの知らせ先。状態が変わるたびに、そのときの値を 1 度届ける (撮る画像が、時刻によって変わらない)。 */
let hearMeters: (meters: Meters) => void = () => {};

/** 鳴っているものの、いまの値を届ける: メーターと、線が動かしている値。 */
export function tellSounding(current: Stage) {
  hearMeters(metersNow(current));
  tellMoving(current);
}

let hearJob: Parameters<typeof Api.onJobChanged>[0] = () => {};

/** 進んでいる仕事を画面に知らせる (アプリ本体では、刻みが知らせる。答えの `job` は、画面は読まない)。 */
export function tellJob({ view: { job, scan, export: exporting, saving } }: Stage) {
  hearJob({
    ...(job && { job }),
    ...(scan && { scan }),
    ...(exporting && { export: exporting }),
    ...(saving && { saving }),
  });
}

const never = () => Promise.resolve(() => {});

export const news = {
  onExternalChange: never,
  onAudioChanged: never,
  onMidiChanged: never,
  onPlayheadMoved: never,
  onProtectionChanged: never,
  onJobChanged(handler) {
    hearJob = handler;
    if (window.aotoStage) tellJob(window.aotoStage);
    return Promise.resolve(() => {});
  },
  onRecordingChanged: never,
  ...performances,
  onJobEnded: never,
  onSamplesChanged: never,
  onSoundsSeen: never,
  onMeters(handler) {
    hearMeters = handler;
    if (window.aotoStage) handler(metersNow(window.aotoStage));
    return Promise.resolve(() => {});
  },
  // 撮影では、窓を閉じる操作はキー (⌘W) から始める。アプリからの知らせは来ない。
  onCloseRequested: never,
} satisfies Partial<typeof Api>;
