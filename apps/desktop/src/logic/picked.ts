// 画面だけの「選んでいるもの」: 開いているスロット、持っているクリップ、右の欄の持ち主。DOM に依存しない。
import type { Project, Track, View } from "../types";
import { lacks } from "./clipContent";
import { placementIn } from "./clips";
import { stillLifted, type Lifted } from "./clipMoves";
import { chainShown, NO_SIDES, sided, type SideNotice, type Sides } from "./sides";
import {
  isPlaced,
  isUnknown,
  openClip,
  openContent,
  sameChosen,
  slotAt,
  slotOf,
  type Chosen,
  type HostId,
  type Placed,
} from "./slots";

/** 帯の音作りのつまみを、たたんでいるか。すべてのトラックで 1 つ (ミキサーの行を、どの列でも同じ高さに並べる)。中身は hooks/useStripFold.ts。 */
export interface StripFold {
  folded: boolean;
  toggle: () => void;
}

import { LINE_CLOSED, lineChanged, type LineChange, type LineShown } from "./songLine";

export type { LineChange } from "./songLine";
export { landedAt, type Lifted } from "./clipMoves";
export type { Chosen, HostId, Slot } from "./slots";
export type { SideNotice } from "./sides";

/** トラックの欄 (画面の右) の、見せている面: デバイスチェーンか、音の行き先 (出力とセンド)。 */
export type PanelFace = "devices" | "routing";

export interface Picked extends Sides {
  /** ピアノロールで開いているスロット (トラックとシーンの ID) か、曲の配置 (クリップの ID)。どちらか 1 つ。画面だけの状態。 */
  selected: Chosen | null;
  /** ⌘X か ⌘C で持っているクリップ。無くなるか、貼って動いたら null。画面だけの状態。 */
  lifted: Lifted | null;
  /** 右の欄を開いているトラックか、マスター。閉じていれば null。画面だけの状態。 */
  chain: HostId | null;
  /** 右の欄に見せる面。閉じているあいだは、使わない。 */
  face: PanelFace;
  /** 曲の画面を開いているか (いなければ、セッションの画面)。画面だけの状態。別の文書に替わったら、セッションに戻る。 */
  song: boolean;
  /** 曲の画面の下の欄に開いている線。別の文書に替わったら、閉じる。 */
  songLine: LineShown;
}

export const NOTHING_PICKED: Picked = {
  selected: null,
  lifted: null,
  chain: null,
  face: "devices",
  song: false,
  songLine: LINE_CLOSED,
  ...NO_SIDES,
};

export type PickEvent =
  | { kind: "selected"; at: Chosen | null }
  | { kind: "lifted"; lifted: Lifted | null }
  | { kind: "chain"; host: HostId | null; face?: PanelFace }
  | { kind: "song"; open: boolean }
  | { kind: "line"; change: LineChange }
  | SideNotice;

/** 選んでいる配置が、別のトラックへ移っていれば、そこ。もとのトラックにあるか、どこにも無ければ null。 */
function placedElsewhere({ track, clip }: Placed, { tracks }: Project): Placed | null {
  const has = (one: Track | undefined) => one !== undefined && placementIn(one, clip) !== undefined;
  // ほとんどいつも、もとのトラックにある: そこだけ見て終わる。
  if (has(tracks.find(({ id }) => id === track))) return null;
  const now = tracks.find((one) => has(one));
  return now ? { track: now.id, clip } : null;
}

/** 選んでいたクリップが、`before` から `project` までのあいだに移った先。移っていなければ null。 */
function movedTo(selected: Chosen | null, before: Project, project: Project): Chosen | null {
  if (isPlaced(selected)) return placedElsewhere(selected, project);
  const clip = selected && slotAt(before, selected)?.slot.clip;
  if (!selected || !clip || slotAt(project, selected)?.slot.clip?.id === clip.id) return null;
  return slotOf(project, clip.id);
}

/**
 * 新しい表示 `project` が届いた。`before` は、いままで見ていた同じ文書の中身 (別の文書か、初めてなら null: 何も選んでいない
 * ところから始める。面と、音を探す欄は、そのまま)。選んでいるクリップが移ったら (移す・その Undo と Redo・画面の外から)、選択はついていく。
 */
export function pickedIn(picked: Picked, project: Project, before: Project | null): Picked {
  const { browser, wide, front } = picked;
  const sides = { browser, wide, front };
  if (before === null) return { ...NOTHING_PICKED, ...sides, face: picked.face };
  const at = movedTo(picked.selected, before, project);
  const { selected, chain, face, songLine } = at === null ? picked : pick(picked, { kind: "selected", at });
  return { selected, lifted: stillLifted(picked.lifted, project), chain, face, song: picked.song, songLine, ...sides };
}

/**
 * クリップの欄に出す表示。`view` に、選んだクリップの中身があれば `view`。無ければ、前に出していた `before` のまま: 同じクリップの、
 * 新しい中身が届くまで。何も開いていないか、別のクリップなら null。選んだクリップのあるところがまだ分からないあいだも、前のまま:
 * 閉じると、打ちかけも、掴んでいるものもなくなる。
 */
export function drawnIn(view: View | null, selected: Chosen | null, before: View | null): View | null {
  if (view && isUnknown(view.project, selected))
    return before?.document === view.document ? { ...before, kept: "lists" } : null;
  const clip = view && openClip(view.project, selected)?.clip.id;
  if (!view || clip === null || clip === undefined) return null;
  if (!lacks(view, clip)) return view;
  const isSameClip = before?.document === view.document && openContent(before.project, selected)?.clip.id === clip;
  return isSameClip ? before : null;
}

/** 選ぶ・持つ・開く。もう選んでいるスロットを選んでも、何も変わらなければ、同じ `picked` を返す (描き直さない)。 */
export function pick(picked: Picked, event: PickEvent): Picked {
  const { selected, chain, face } = picked;
  switch (event.kind) {
    case "selected": {
      // 右の欄は、トラックのものなら、選んだトラックについていく (面は同じまま)。マスターの欄は、そのまま。
      const follows = typeof chain === "number" && event.at !== null ? event.at.track : chain;
      // 線の欄も、同じ。
      const line = event.at === null ? picked.songLine : lineChanged(picked.songLine, { track: event.at.track });
      const isSame = sameChosen(selected, event.at) && follows === chain && line === picked.songLine;
      return isSame ? picked : { ...picked, selected: event.at, chain: follows, songLine: line };
    }
    case "lifted":
      return { ...picked, lifted: event.lifted };
    case "chain":
      return chainShown({ ...picked, chain: event.host, face: event.face ?? face });
    case "browser":
    case "wide":
      return sided(picked, event);
    case "song":
      return event.open === picked.song ? picked : { ...picked, song: event.open };
    case "line": {
      const line = lineChanged(picked.songLine, event.change);
      return line === picked.songLine ? picked : { ...picked, songLine: line };
    }
    default:
      return event satisfies never;
  }
}

/** `state` の、選んでいるものを {@link pick} したもの。何も変わらなければ、同じ `state`。 */
export function repicked<State extends Picked>(state: State, event: PickEvent): State {
  const picked = pick(state, event);
  return picked === state ? state : { ...state, ...picked };
}
