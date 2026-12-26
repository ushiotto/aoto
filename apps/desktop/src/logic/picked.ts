// 画面だけの「選んでいるもの」: 開いているスロット、持っているクリップ、右の欄の持ち主。DOM に依存しない。
import type { Project } from "../types";
import { stillLifted, type Lifted } from "./clipMoves";
import type { HostId, Slot } from "./slots";

export { landedAt, type Lifted } from "./clipMoves";
export type { HostId, Slot } from "./slots";

/** トラックの欄 (画面の右) の、見せている面: デバイスチェーンか、音の行き先 (出力とセンド)。 */
export type PanelFace = "devices" | "routing";

export interface Picked {
  /** ピアノロールで開いているスロット (トラックとシーンの ID)。画面だけの状態。 */
  selected: Slot | null;
  /** ⌘X か ⌘C で持っているクリップ。無くなるか、貼って動いたら null。画面だけの状態。 */
  lifted: Lifted | null;
  /** 右の欄を開いているトラックか、マスター。閉じていれば null。画面だけの状態。 */
  chain: HostId | null;
  /** 右の欄に見せる面。閉じているあいだは、使わない。 */
  face: PanelFace;
}

export const NOTHING_PICKED: Picked = { selected: null, lifted: null, chain: null, face: "devices" };

export type PickEvent =
  | { kind: "selected"; at: Slot }
  | { kind: "lifted"; lifted: Lifted | null }
  | { kind: "chain"; host: HostId | null; face?: PanelFace };

/** 新しい表示が届いた。別の文書のものなら、何も選んでいないところから始める (面だけは、そのまま)。 */
export const pickedIn = ({ selected, lifted, chain, face }: Picked, project: Project, sameDocument: boolean): Picked =>
  sameDocument ? { selected, lifted: stillLifted(lifted, project), chain, face } : { ...NOTHING_PICKED, face };

export function pick({ selected, lifted, chain, face }: Picked, event: PickEvent): Picked {
  switch (event.kind) {
    case "selected":
      // 右の欄は、トラックのものなら、選んだトラックについていく (面は同じまま)。マスターの欄は、そのまま。
      return { selected: event.at, lifted, chain: typeof chain === "number" ? event.at.track : chain, face };
    case "lifted":
      return { selected, lifted: event.lifted, chain, face };
    case "chain":
      return { selected, lifted, chain: event.host, face: event.face ?? face };
    default:
      return event satisfies never;
  }
}
