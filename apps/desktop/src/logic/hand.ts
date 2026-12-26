// つまみの値の状態機械: 掴んでいる値と、まだ答えの届いていない値。DOM にも React にも時計にも依存しない。
//
// 画面のどのつまみ・ハンドル・矢印・ホイール・打ち込み・既定値に戻す操作も、ここ 1 つに出来事を渡し、ここから
// 「画面に出す値」と「送るもの」を受け取る。何を送ったかを、ほかの場所で覚えない。送る順番は src/logic/outbox.ts、
// 2 つをつなぐのは src/logic/editor.ts。
//
// - 画面に出す値は、アプリの値に、未確定の値 (古い順) と、掴んでいる値を重ねたもの ({@link withHand})。次の操作は、そこから始まる。
// - 自分の答えとほかの変更は、値ではなく、どこから来た表示かと revision で見分ける ({@link arrive})。
import type { Project, View } from "../types";
import type { ScreenCommand } from "./action";
import type { KnobParam } from "./chain";
import { findKnobs, withValues, type Owner, type Values } from "./knobs";
import { dependents, type Delivery } from "./outbox";
import { findDevice } from "./devices";
import { reloadsAfter } from "./refusal";
import { isPlace, soundOf } from "./sampler";
import { changed, grab, turned, undone, type Turn } from "./turn";
import { isNewer } from "./viewOrder";

/** 送ったか、送る列に並んでいて、まだ答えの届いていない書き換え。 */
export interface Edit extends Values {
  id: number;
  touches: readonly string[];
}

export interface Hand {
  /** 最後に採ったアプリの表示。 */
  seen: View | null;
  /** 未確定の書き換え (古い順)。 */
  edits: readonly Edit[];
  /** 掴んで動かしているもの。 */
  drag: Turn | null;
  /** 次の書き換えの番号。 */
  next: number;
}

export const EMPTY_HAND: Hand = { seen: null, edits: [], drag: null, next: 1 };

/** ポインターの出来事。`grip` は、このドラッグの名前: 終わったドラッグの出来事は、次のドラッグに当たらない。 */
export type TurnEvent =
  | { kind: "press"; grip: string; owner: Owner; params: readonly KnobParam[]; pointer: readonly number[] }
  | { kind: "move"; grip: string; pointer: readonly number[]; fine: boolean }
  /** その場で放す: 離した、ポインターを失った、窓がうしろに回った、ダイアログが出た。 */
  | { kind: "release"; grip: string }
  /** 掴む前の値に戻して放す (Escape)。 */
  | { kind: "cancel"; grip: string };

export type HandEvent =
  | TurnEvent
  /** 決まった値にする: 矢印やホイールの刻み、打ち込み、既定値。 */
  | ({ kind: "set" } & Values)
  /** 自分の依頼の行く末。値の書き換えなら、その番号 (ほかの操作なら null)。 */
  | { kind: "delivered"; edit: number | null; delivery: Delivery }
  /** 自分の依頼への答えではない表示 (CLI の変更、読み直し)。 */
  | { kind: "foreign"; view: View };

/** 送るもの。`grip` が同じなら、Undo の 1 段になる (null なら、間の長さで区切る: src/logic/gesture.ts)。 */
export interface Send {
  edit: Edit;
  commands: readonly ScreenCommand[];
  grip: string | null;
}

interface Step {
  hand: Hand;
  send: Send | null;
}

const touchesOf = (owner: Owner, params: readonly KnobParam[]) => params.map((param) => `${owner}:${param}`);
const heldBy = (drag: Turn) => ({
  touches: touchesOf(
    drag.owner,
    drag.axes.map((axis) => axis.param),
  ),
});
const quiet = (hand: Hand): Step => ({ hand, send: null });

/** 画面に出すプロジェクト: `project` に、未確定の値と、掴んでいる値を重ねたもの。 */
export const withHand = ({ edits, drag }: Hand, project: Project): Project =>
  withValues(project, [...edits, ...(drag === null ? [] : [{ owner: drag.owner, values: drag.axes }])]);

/** 書き換えを 1 つ、未確定の列に足して、送る。持ち主がもう無ければ、何もしない。 */
function edited(hand: Hand, { owner, values }: Values, grip: string | null): Step {
  const found = hand.seen && findKnobs(hand.seen.project, owner);
  if (found === null) return quiet(hand);
  const touches = touchesOf(
    owner,
    values.map(({ param }) => param),
  );
  const edit: Edit = { id: hand.next, owner, values, touches };
  return {
    hand: { ...hand, edits: [...hand.edits, edit], next: hand.next + 1 },
    send: { edit, commands: values.map(({ param, value }) => found.set(param, value)), grip },
  };
}

/** 掴んでいるもの (`grip` のドラッグ) への出来事。 */
function turning(hand: Hand, event: Exclude<TurnEvent, { kind: "press" }>): Step {
  const { drag } = hand;
  if (drag?.grip !== event.grip) return quiet(hand);
  if (event.kind === "release") return quiet({ ...hand, drag: null });
  const next = event.kind === "move" ? turned(drag, event.pointer, event.fine) : undone(drag);
  const kept = { ...hand, drag: event.kind === "move" ? next : null };
  return changed(drag, next) ? edited(kept, { owner: next.owner, values: next.axes }, next.grip) : quiet(kept);
}

/** 掴む。始まりの値は、画面に出ている値。もう何か掴んでいれば、何もしない。 */
function pressed(hand: Hand, { grip, owner, params, pointer }: Extract<TurnEvent, { kind: "press" }>): Hand {
  if (hand.seen === null || hand.drag !== null) return hand;
  const found = findKnobs(withHand(hand, hand.seen.project), owner);
  return found === null ? hand : { ...hand, drag: grab(grip, owner, found, params, pointer) };
}

/** 掴んでいる値を、`before` と `after` のあいだで、だれかが変えたか。 */
function moved(drag: Turn, before: View, after: View): boolean {
  const [was, is] = [findKnobs(before.project, drag.owner), findKnobs(after.project, drag.owner)];
  if (was === null || is === null) return true;
  return drag.axes.some(({ param }) => was.read(param) !== is.read(param));
}

/** 音の中の場所を指す値が、別の音 (中身) のものになったか。同じ値でも、もう見ていた場所ではない。 */
function displaced(owner: Owner, params: readonly KnobParam[], before: View, after: View): boolean {
  if (typeof owner === "string" || !params.some((param) => isPlace(param))) return false;
  const found = findDevice(before.project, owner);
  return found !== null && soundOf(before.project, found.track.id) !== soundOf(after.project, found.track.id);
}

/**
 * 新しい表示が届いた。`from` は、自分の値の書き換えの答え・自分のほかの操作の答え・それ以外 (ほかの誰かの変更)。
 *
 * - 自分の書き換えの答え: 前提の revision が合っていたから通った。あいだに、ほかの変更はない。続ける。
 * - 自分のほかの操作 (Undo など) が、掴んでいる値を変えた: このあとに送る値が並んでいなければ、そこで放す。
 * - ほかの誰かが revision を進めた: 答えを待っていた書き換えは、もうこの表示に入っているか、前提が違って断られる。
 *   どちらでも、この表示が正しい。掴んでいる値が変わっていたら・待っていて変わったかを言えないなら、そこで放す。
 * - サンプラーの音が替わった: だれが替えても、その音の中の場所を掴んでいたら放し、待っていた書き換えもやめる。
 */
function arrive(hand: Hand, view: View, from: "edit" | "operation" | "foreign"): Hand {
  const { seen, drag } = hand;
  if (!isNewer(view, seen)) return hand;
  if (seen?.document !== view.document) return { ...hand, seen: view, edits: [], drag: null };
  const waiting = drag !== null && dependents(heldBy(drag).touches, hand.edits).length > 0;
  const others = from === "foreign" && view.revision !== seen.revision;
  const taken = drag !== null && from !== "edit" && moved(drag, seen, view);
  const ended = others ? waiting || taken : taken && !waiting;
  const alive = (owner: Owner, values: readonly { param: KnobParam }[]) =>
    findKnobs(view.project, owner) !== null &&
    !displaced(
      owner,
      values.map(({ param }) => param),
      seen,
      view,
    );
  return {
    ...hand,
    seen: view,
    edits: others ? [] : hand.edits.filter(({ owner, values }) => alive(owner, values)),
    drag: drag === null || ended || !alive(drag.owner, drag.axes) ? null : drag,
  };
}

/** 自分の依頼の行く末。断られたら、その値から始めたものを、すべてやめる (列も、同じものを送らない)。 */
function delivered(hand: Hand, edit: number | null, delivery: Delivery): Hand {
  const refused = hand.edits.find(({ id }) => id === edit);
  const rest = refused === undefined ? hand : { ...hand, edits: hand.edits.filter((one) => one !== refused) };
  if (!delivery.sent) return rest;
  const { outcome } = delivery;
  if (outcome.ok) return arrive(rest, outcome.view, edit === null ? "operation" : "edit");
  if (reloadsAfter(outcome.refusal)) return { ...hand, edits: [], drag: null };
  if (refused === undefined) return rest;
  const drag = hand.drag === null ? [] : [heldBy(hand.drag)];
  const based = dependents(refused.touches, [...rest.edits, ...drag]);
  return {
    ...rest,
    edits: rest.edits.filter((one) => !based.includes(one)),
    drag: drag.some((one) => based.includes(one)) ? null : hand.drag,
  };
}

/** 出来事を 1 つ受けて、次の状態と、送るもの (無ければ null) を返す。 */
export function step(hand: Hand, event: HandEvent): Step {
  switch (event.kind) {
    case "press":
      return quiet(pressed(hand, event));
    case "move":
    case "release":
    case "cancel":
      return turning(hand, event);
    case "set": {
      // 掴んでいる値を、ほかの操作で決めたら、あとの操作が勝つ。
      const touches = touchesOf(
        event.owner,
        event.values.map(({ param }) => param),
      );
      const over = hand.drag !== null && dependents(touches, [heldBy(hand.drag)]).length > 0;
      return edited(over ? { ...hand, drag: null } : hand, event, null);
    }
    case "delivered":
      return quiet(delivered(hand, event.edit, event.delivery));
    case "foreign":
      return quiet(arrive(hand, event.view, "foreign"));
    default:
      return event satisfies never;
  }
}
