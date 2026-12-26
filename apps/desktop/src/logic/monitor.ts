// 入力の音を聞く (モニター): 依頼と、画面に出す言葉。React にも Tauri にも依存しない。
//
// トラックに保存するのは「聞くなら、どこで・いつ」だけ。マイクを開いてスピーカーに出し始めるのは、この起動で、この曲について
// 頼んだときだけで、いま聞いているかを決めるのはアプリ (音声の状態の `monitoring`)。画面は、届いたものを出すだけ。
import type { AudioRefusalReason, AudioStatus, Monitor, Monitoring, Project, View } from "../types";
import { hearsInput } from "./clips";
import type { ListenRequest } from "./request";

export const MONITORS: readonly Monitor[] = ["off", "auto", "in"];
export const MONITOR_NAMES: Readonly<Record<Monitor, string>> = { off: "Off", auto: "Auto", in: "In" };

/**
 * 入力の音を聞き始める・やめる。前提は、見ていた文書だけ: 続けて編集していても、だれかが編集していても、すぐ止められる。
 * 聞き始めるときは、見ていた番号も添える: 遅れて届いた依頼が、やめたあと・入力を失ったあとに、また聞き始めることはない。
 */
export const listenRequest = (
  { document }: Pick<View, "document">,
  { turn }: Pick<Monitoring, "turn">,
  listening: boolean,
): ListenRequest => ({
  op: "monitor_listen",
  listening,
  ...(listening ? { turn } : {}),
  expected_document: document,
});

/** モニターの帯に出すもの。 */
export interface MonitorText {
  title: string;
  detail: string;
  /** ボタンを押すと頼むこと。 */
  listen: boolean;
  look: "live" | "troubled" | "idle";
}

const HOWL = "マイクがスピーカーの音を拾うと、大きな音で回ります (ハウリング)。ヘッドホンで聞いてください";

/** 聞けなくなった理由と、することの言葉。ここに無い理由は、アプリの文をそのまま出す。 */
const TROUBLES: Readonly<Partial<Record<AudioRefusalReason, string>>> = {
  permission_denied:
    "macOS が、aoto にマイクを使わせていません。システム設定の「プライバシーとセキュリティ」→「マイク」で aoto を許可して、もう 1 度押してください",
  no_device: "入力デバイスがありません。マイクかオーディオインターフェースをつないで、もう 1 度押してください",
  unknown_device: "選んだ入力デバイスが見つかりません。音声の設定の Input で選び直してください",
  unsupported_input: "選んだ入力チャンネルが、デバイスにありません。音声の設定の Input で選び直してください",
  input_lost: "入力デバイスがいなくなったか、設定が変わりました。つなぎ直して、もう 1 度押してください",
  open_failed: "入力デバイスを開けませんでした。ほかのアプリが使っていないかを確かめて、もう 1 度押してください",
};

/** 聞くことにしてあるトラックの名前。 */
const listeners = ({ tracks }: Project): string[] =>
  tracks.filter((track) => hearsInput(track) && track.strip.monitor !== "off").map(({ name }) => name);

/** 名前の列。長い名前や、たくさんのトラックで、注意が画面の外へ押し出されないよう、短くする。 */
function namesText(names: readonly string[]): string {
  const short = names.slice(0, 2).map((name) => (name.length > 16 ? `${name.slice(0, 15)}…` : name));
  return `${short.join("、")}${names.length > 2 ? ` ほか ${names.length - 2} 本` : ""}`;
}

/** 遅れと、途切れ・捨てた回数。動き続けるので、帯の文とは別に出す (文の中だと、変わるたびに読み上げられる)。 */
export function qualityText({ state, latency_ms: latency, underruns, overruns }: Monitoring): string {
  if (state !== "on") return "";
  return [
    ...(latency === null ? [] : [`遅れ ${latency} ms`]),
    ...(underruns > 0 ? [`途切れ ${underruns} 回`] : []),
    ...(overruns > 0 ? [`読み飛ばし ${overruns} 回`] : []),
  ].join(" · ");
}

const lines = (...text: string[]) => text.join(" · ");

/** モニターの帯の文。聞くトラックも、頼んだことも、聞けなくなった知らせも無ければ null。 */
export function monitorText(project: Project, status: AudioStatus | null): MonitorText | null {
  const names = listeners(project);
  const monitoring = status?.monitoring;
  if (monitoring === undefined) return null;
  switch (monitoring.state) {
    case "off":
      if (names.length === 0) return null;
      return { title: "入力は聞いていません", detail: lines(namesText(names), HOWL), listen: true, look: "idle" };
    case "failed": {
      // 聞くトラックが無くなったら、直すこともない。
      if (names.length === 0) return null;
      const { reason, message } = monitoring.refusal;
      return {
        title: "入力を聞けません",
        detail: lines(TROUBLES[reason] ?? message, HOWL),
        listen: true,
        look: "troubled",
      };
    }
    case "opening":
      return {
        title: "入力を開いています",
        detail: lines("macOS がマイクの使用を尋ねていたら、許可してください", HOWL),
        listen: false,
        look: "idle",
      };
    case "idle":
      return {
        title: "聞くトラックを待っています",
        detail: lines(
          names.length === 0
            ? "トラックの Mon を Auto か In にすると聞こえます"
            : "Auto のトラックは、録音の対象 (R) にすると聞こえます",
          HOWL,
        ),
        listen: false,
        look: "idle",
      };
    case "on":
      return {
        title: "入力を聞いています",
        detail: HOWL,
        listen: false,
        look: "live",
      };
    default:
      return monitoring satisfies never;
  }
}
