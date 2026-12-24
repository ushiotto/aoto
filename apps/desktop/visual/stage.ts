// 偽の API (visual/fakeApi.ts) が演じる舞台。Playwright 側が作ってページに渡し、ブラウザの中の偽物が読む。
import type { Command, Project, Request, Runtime, View } from "../src/types";

/** 台本の 1 手: この Command を送ると、こうなる。crates/aoto-harness/tests/gui_scripts.rs が実際のモデルから作る。 */
export type Step =
  { command: Command; project: Project; revision: number; runtime: Runtime } | { command: Command; error: string };

/** 台本 (visual/scripts/<名前>.ts)。 */
export interface Script {
  project: Project;
  /** `project` の revision (成功した編集の数。再生では増えない)。 */
  revision: number;
  /** 何が鳴っているか。 */
  runtime: Runtime;
  steps: Step[];
}

export interface Stage {
  /** いまの状態。 */
  view: View;
  /** まだ起きていない手 (先頭が次)。 */
  steps: Step[];
  /** 台本に無い依頼にも、状態を変えずに「成功」と答える (機能地図で、どの操作が何を送るかだけを見るとき)。 */
  lenient: boolean;
  /** 画面から届いた依頼 (古い順)。 */
  received: Request[];
}

declare global {
  interface Window {
    aotoStage?: Stage;
  }
}
