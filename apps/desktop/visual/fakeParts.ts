// 偽の API が画面に渡す表示の形: アプリ本体と同じく、クリップは要約で、中身は、開いているものが変わったときと、読まれたときだけ。
import type { Outcome } from "../src/logic/refusal";
import type { ClipRequest } from "../src/logic/request";
import { createOpened, createSentSongs, summarize } from "../src/test/summary";
import type { View } from "../src/types";
import type { WholeView } from "./stage";

/** 画面に渡した中身の覚え。 */
const opened = createOpened();
export const songs = createSentSongs();
const summarized = (view: WholeView): View => ({ ...view, project: summarize(view.project, null) });

/** 画面に渡す表示。 */
export const given = (view: WholeView): View => opened.show(summarized(view));

/** 開いたクリップを読んだ答え。 */
export const clipBy = (view: WholeView, { scene }: ClipRequest): Outcome =>
  opened.read(summarized(view), typeof scene === "object" && "clip" in scene ? scene.clip : null);
