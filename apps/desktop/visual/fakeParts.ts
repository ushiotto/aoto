// 偽の API が画面に渡す表示の形: アプリ本体と同じく、クリップと線は要約で、中身は、開いているものが変わったときと、読まれたときだけ。
import type * as Api from "../src/api";
import { drawnDisk } from "../src/logic/onDisk";
import type { ClipRequest, LineRequest } from "../src/logic/request";
import type { SentOutcome } from "../src/logic/refusal";
import { createOpenedLines } from "../src/test/linesSent";
import { createSentLists } from "../src/test/sentLists";
import { clipOf, createOpened, summarize } from "../src/test/summary";
import type { View } from "../src/types";
import type { WholeView } from "./stage";

/** 画面に渡した中身の覚え。 */
const opened = createOpened();
const lines = createOpenedLines();
export const songs = createSentLists();
const summarized = ({ on_disk: disk, ...view }: WholeView): View => ({
  ...view,
  ...drawnDisk(disk),
  project: summarize(view.project, null),
});

/** 画面に渡す表示。 */
export const given = (view: WholeView): View => lines.show(opened.show(summarized(view)));

/** 開いたクリップを読んだ答え。 */
export function clipBy(view: WholeView, request: ClipRequest): SentOutcome {
  const read = opened.read(summarized(view), clipOf(request));
  return songs.answer(read.ok ? { ok: true, view: lines.numbered(read.view) } : read);
}

/** 開いた、曲の時間の線を読んだ答え。 */
export const lineBy = (view: WholeView, request: LineRequest): SentOutcome =>
  songs.answer(lines.read(opened.show(summarized(view)), request));

/** 人の手がすること: ファイルを選ぶ、Finder から運んでくる。 */
export const hands = {
  pickFileToOpen: () => Promise.resolve("/Users/demo/Music/other.aoto"),
  pickFileToSave: (current) => Promise.resolve(current ?? "/Users/demo/Music/untitled.aoto"),
  pickFileToExport: () => Promise.resolve("/Users/demo/Music/night drive.wav"),
  pickNewFolder: () => Promise.resolve("/Users/demo/Music/night drive stems"),
  pickAudioFile: () => Promise.resolve("/Users/demo/Music/samples/kick.wav"),
  pickMidiFile: () => Promise.resolve("/Users/demo/Music/break.mid"),
  pickMidiFileToSave: (suggested) => Promise.resolve(`/Users/demo/Music/${suggested}`),
  pickFolder: () => Promise.resolve("/Users/demo/Music/shared"),
  confirmDiscard: () => Promise.resolve(true),
  /** 運んでくるのは、撮る側 (`window.aotoDragFile`)。 */
  onFileDrag(handler) {
    window.aotoDragFile = handler;
    return Promise.resolve(() => {});
  },
} satisfies Partial<typeof Api>;
