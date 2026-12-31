// 録音の進みと結果を、画面に出す言葉にする。React にも Tauri にも依存しない (どれが新しいかは src/logic/recording.ts)。
import type { AudioRefusalReason, Recording, TakeEnd, TakeGap, TakeResult, TakeSummary, View } from "../types";
import { slotAt } from "./slots";

type Kept = Extract<TakeResult["fate"], { state: "kept" }>;

/** `45.2 秒`、`2 分 05 秒`。 */
export function lengthText(frames: number, sampleRate: number): string {
  const seconds = frames / Math.max(1, sampleRate);
  if (seconds < 60) return `${(Math.floor(seconds * 10) / 10).toFixed(1)} 秒`;
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)} 分 ${String(whole % 60).padStart(2, "0")} 秒`;
}

const millis = (frames: number, sampleRate: number): string =>
  `${Math.max(1, Math.round((frames / Math.max(1, sampleRate)) * 1000))} ms`;

/** 録っているスロットの名前。別の文書のものか、もう無ければ、そのこと。 */
export function placeOf(
  { document, track, scene }: Pick<Recording, "document" | "track" | "scene">,
  view: View,
): string {
  if (document !== view.document) return "前の文書のスロット";
  const found = slotAt(view.project, { track, scene });
  return found === null ? "もう無いスロット" : `${found.track.name} › シーン ${found.slot.number}`;
}

/** 始まりを待っているときに、何を待っているか。 */
export function awaited({ project, runtime }: View): string {
  if (!runtime.transport.playing) return "再生すると録りはじめます";
  return project.transport.punch.enabled ? "パンチの範囲を待っています" : "次の境界から録ります";
}

/** 進んでいる録音の、見出しと説明。 */
export interface LiveText {
  title: string;
  detail: string;
  /** まだ終えるよう頼めるか。 */
  stoppable: boolean;
}

export function liveText(recording: Recording, view: View): LiveText {
  const place = placeOf(recording, view);
  switch (recording.state) {
    case "opening":
      return {
        title: "入力を開いています",
        detail: `${place} · macOS がマイクの使用を尋ねていたら、許可してください`,
        stoppable: true,
      };
    case "waiting":
      return { title: "録音待ち", detail: `${place} · ${awaited(view)}`, stoppable: true };
    case "recording":
      return { title: "録音中", detail: place, stoppable: true };
    case "finishing":
      return { title: "録り終えました", detail: `${place} · 残りの音を書いています`, stoppable: false };
    case "publishing":
      return { title: "録り終えました", detail: `${place} · クリップにしています`, stoppable: false };
    default:
      return recording.state satisfies never;
  }
}

/** 頼まれたとおりではない終わり方。頼まれて終わった・パンチの終わりまで録ったなら、書くことはない。 */
export const ENDS: Readonly<Record<TakeEnd, string | null>> = {
  asked: null,
  punched_out: null,
  transport_stopped: "曲が止まったので、そこで終わりました",
  moved: "曲の位置が動いたので、そこで終わりました",
  document_replaced: "別の文書を開いたので、そこで終わりました",
  output_lost: "音声の出力が止まったので、そこで終わりました",
  input_lost: "入力が止まったので、そこで終わりました",
  write_failed: "ディスクに書けなくなったので、そこで終わりました",
  too_long: "1 本の長さの上限に来たので、そこで終わりました",
  crowded: "曲の折り返しが多すぎたので、そこで終わりました",
  song_full: "曲がいっぱいになったので、そこで終わりました",
  clip_left: "クリップが鳴りやんだので、そこで終わりました",
  clip_full: "クリップがノートでいっぱいになったので、そこで終わりました",
  quit: "アプリを終えたので、そこで終わりました",
};

/** クリップにできなかった理由。文は種類から作る: アプリの文 (英語。CLI での入れ方・捨て方も) は出さない。 */
function keptText({ reason, track, scene }: Kept): string {
  switch (reason) {
    case "slot_taken":
      return `${track} › ${scene} には、もうほかのクリップがあります`;
    case "track_gone":
      return `トラック「${track}」が、もうありません`;
    case "scene_gone":
      return `シーン「${scene}」が、もうありません`;
    case "other_document":
      return "録っているあいだに、別の文書を開きました";
    case "quitting":
      return "アプリを終えるところでした";
    case "cancelled":
      return "クリップにするのを、途中でやめました";
    case "failed":
      return "音声ファイルをプロジェクトに取り込めませんでした。ディスクの空きと、保存先に書き込めるかを確かめてください";
    default:
      return reason satisfies never;
  }
}

/** 入力を使えなかった理由と、することの言葉。ここに無い理由は、アプリの文をそのまま出す。 */
const REFUSALS: Readonly<Partial<Record<AudioRefusalReason, string>>> = {
  permission_denied:
    "macOS が、aoto にマイクを使わせていません。システム設定の「プライバシーとセキュリティ」→「マイク」で aoto を許可して、もう 1 度録音してください",
  no_device: "入力デバイスがありません。マイクかオーディオインターフェースをつないで、もう 1 度録音してください",
  unknown_device: "選んだ入力デバイスが見つかりません。音声の設定の Input で選び直してください",
  unsupported_input: "選んだ入力チャンネルが、デバイスにありません。音声の設定の Input で選び直してください",
  input_lost: "入力デバイスがいなくなったか、設定が変わりました。つなぎ直して、もう 1 度録音してください",
  open_failed: "入力デバイスを開けませんでした。ほかのアプリが使っていないかを確かめて、もう 1 度録音してください",
  input_busy: "前の録音の入力が、まだ閉じていません。少し待って、もう 1 度録音してください",
  not_playing: "音声の出力が止まっているか、開き直されました。もう 1 度録音してください",
};

/** 欠けたところ。無音で埋めたものと、終わりが切れたものを分ける。 */
function gapsText(gaps: readonly TakeGap[], sampleRate: number): string[] {
  const filled = gaps.filter(({ why }) => why !== "cut");
  const lost = filled.reduce((sum, { frames }) => sum + frames, 0);
  return [
    ...(filled.length > 0 ? [`欠け ${filled.length} か所 (計 ${millis(lost, sampleRate)}。無音で埋めました)`] : []),
    ...(filled.length < gaps.length ? ["終わりが、頼んだところより手前で切れています"] : []),
  ];
}

/** テイクの、聞く前に知っておくこと。 */
function summaryNotes(summary: TakeSummary | null, sampleRate: number): string[] {
  if (summary === null) return [];
  const { silent, drifted, slip_frames: slip, timed } = summary;
  return [
    ...(silent
      ? [
          "届いた音は、すべて無音でした。ミュートしていなければ、システム設定の「プライバシーとセキュリティ」→「マイク」を確かめてください",
        ]
      : []),
    ...(drifted && slip !== null ? [`入力と出力の時計が ${millis(Math.abs(slip), sampleRate)} ずれました`] : []),
    ...(timed ? [] : ["デバイスが時刻を言わないので、頭の位置は見積もりです"]),
  ];
}

/** 欠けと、聞く前に知っておくこと。 */
export const soundNotes = (gaps: readonly TakeGap[], summary: TakeSummary | null, sampleRate: number): string[] => [
  ...gapsText(gaps, sampleRate),
  ...summaryNotes(summary, sampleRate),
];

/** 終わった録音の、見出しと、知っておくこと。 */
export interface ResultText {
  title: string;
  notes: string[];
  /** うまくいかなかったことがあるか (色で知らせる)。 */
  troubled: boolean;
}

function titleOf({ fate, frames, sample_rate: rate }: TakeResult): string {
  switch (fate.state) {
    case "nothing":
      return "録音しませんでした";
    case "placed":
      return `録音しました (${lengthText(frames, rate)})`;
    case "kept":
      return `クリップにできず、テイクとして残しました (${lengthText(frames, rate)})`;
    default:
      return fate satisfies never;
  }
}

/** 終わった録音の結果。何が残って、何が欠けて、次に何をすればよいか。 */
export function resultText(result: TakeResult): ResultText {
  const { fate, sample_rate: rate, summary, gaps, xruns = 0, trouble, refusal } = result;
  const refused = refusal === undefined ? null : (REFUSALS[refusal.reason] ?? refusal.message);
  const end = summary === null ? null : ENDS[summary.end];
  const notes = [
    refused,
    end,
    fate.state === "kept" ? `理由: ${keptText(fate)}` : null,
    ...soundNotes(gaps, summary, rate),
    xruns > 0 ? `入力の取りこぼしの知らせ ${xruns} 回` : null,
    trouble ?? null,
    fate.state === "kept" ? "「テイク…」から、空いているスロットに入れられます" : null,
  ].filter((note) => note !== null);
  return { title: titleOf(result), notes, troubled: fate.state !== "placed" || notes.length > 0 };
}

/** 録音の帯に出す文: 進んでいる録音か、まだ片づけていない結果。 */
export interface BarText {
  label: string;
  title: string;
  detail: string;
  /** 見た目の種類 (CSS のクラス)。 */
  look: "live" | "troubled" | "done";
}

/** 録音の帯の文。録音も、`putAway` (片づけた結果) のほかの結果も無ければ null。 */
export function barText(view: View, putAway: readonly string[]): BarText | null {
  const { recording, take } = view;
  if (recording !== undefined) {
    const { title, detail } = liveText(recording, view);
    return { label: "録音", title, detail, look: "live" };
  }
  if (take === undefined || putAway.includes(take.take)) return null;
  const { title, notes, troubled } = resultText(take);
  return { label: "録音の結果", title, detail: notes.join(" · "), look: troubled ? "troubled" : "done" };
}
