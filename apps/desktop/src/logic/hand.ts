// つまみの値の状態機械: 掴んでいる値と、まだ答えの届いていない値。DOM にも React にも時計にも依存しない。
//
// 画面のどのつまみ・ハンドル・矢印・ホイール・打ち込み・既定値に戻す操作も、ここ 1 つに出来事を渡し、ここから
// 「画面に出す値」と「送るもの」を受け取る。何を送ったかを、ほかの場所で覚えない。送る順番は src/logic/outbox.ts、
// 2 つをつなぐのは src/logic/editor.ts。
//
// - 画面に出す値は、アプリの値に、未確定の値 (古い順) と、掴んでいる値を重ねたもの ({@link withHand})。次の操作は、そこから始まる。
// - 自分の答えとほかの変更は、値ではなく、どこから来た表示かと revision で見分ける ({@link arrive})。
import type { Project, View } from "../types";
import type { SentCommand } from "./action";
import type { KnobParam } from "./chain";
import { placeEdge, sharedName } from "./clipKnobs";
import { stillOn, type Held } from "./held";
import { findKnobs, isThere, settingValues, withValues, type Values } from "./knobs";
import { dependents, type Delivery } from "./waiting";
import { reloadsAfter } from "./refusal";
import { changed, grab, turned, undone, type Turn, type Under } from "./turn";
import { completed, isNewer } from "./viewOrder";

/** 送ったか、送る列に並んでいて、まだ答えの届いていない書き換え。 */
export interface Edit extends Values {
  id: number;
  /** 何に対して決めた値か。送る直前にも、これを確かめる (src/logic/editor.ts)。 */
  held: Held;
  touches: readonly string[];
}

/** 両端を運ぶ書き換えの、動かしている端 ({@link placeEdge})。 */
export const edgeOf = ({ values }: Values): string => placeEdge(values[0]?.param);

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
  | { kind: "press"; grip: string; held: Held; params: readonly KnobParam[]; pointer: readonly number[] }
  | { kind: "move"; grip: string; pointer: readonly number[]; fine: boolean }
  /** その場で放す: 離した、ポインターを失った、窓がうしろに回った、ダイアログが出た。 */
  | { kind: "release"; grip: string }
  /** 掴んでいた部品が消えた。まだ送っていない値は、送らない。 */
  | { kind: "gone"; grip: string }
  /** 掴む前の値に戻して放す (Escape)。 */
  | { kind: "cancel"; grip: string };

export type HandEvent =
  | TurnEvent
  /** 決まった値にする: 矢印やホイールの刻み、打ち込み、既定値。 */
  | { kind: "set"; held: Held; values: Values["values"] }
  /** 自分の依頼の行く末。値の書き換えなら、その番号 (ほかの操作なら null)。 */
  | { kind: "delivered"; edit: number | null; delivery: Delivery }
  /** 自分の依頼への答えではない表示 (CLI の変更、読み直し)。 */
  | { kind: "foreign"; view: View }
  /** 開いたクリップを読んだ答え (src/logic/openClip.ts)。 */
  | { kind: "opened"; view: View };

/**
 * 送るもの。`commands` は、いまのアプリの値で作ったもの。前の自分の依頼 (Undo など) が中身を変えるかもしれないので、送る直前に、
 * その答えの中身から作り直す (`settingValues`)。`grip` が同じなら、Undo の 1 段になる (null なら、間の長さで区切る: src/logic/gesture.ts)。 */
export interface Send {
  edit: Edit;
  commands: readonly SentCommand[];
  grip: string | null;
  /** そのあとで送る、線に返す Command。 */
  back?: readonly SentCommand[];
}

interface Step {
  hand: Hand;
  send: Send | null;
}

const touchesOf = (owner: Held["owner"], params: readonly KnobParam[]) =>
  params.map((param) => `${owner}:${sharedName(param)}`);
/** 掴んで動かしている値の名前。 */
export const touchedBy = (drag: Turn): string[] =>
  touchesOf(
    drag.held.owner,
    drag.axes.map((axis) => axis.param),
  );
const heldBy = (drag: Turn) => ({ touches: touchedBy(drag) });
const quiet = (hand: Hand): Step => ({ hand, send: null });

/** 画面に出すプロジェクト: `project` に、未確定の値と、掴んでいる値を重ねたもの。 */
export const withHand = ({ edits, drag }: Hand, project: Project): Project =>
  withValues(project, [...edits, ...(drag === null ? [] : [{ owner: drag.held.owner, values: drag.axes }])]);

/** 書き換えを 1 つ、未確定の列に足して、送る。持ち主がもう無ければ、何もしない。 */
function edited(hand: Hand, held: Held, values: Values["values"], grip: string | null): Step {
  const { owner } = held;
  const commands = hand.seen && settingValues(hand.seen.project, { owner, values });
  if (commands === null) return quiet(hand);
  const touches = touchesOf(
    owner,
    values.map(({ param }) => param),
  );
  const edit: Edit = { id: hand.next, held, owner, values, touches };
  return {
    hand: { ...hand, edits: [...hand.edits, edit], next: hand.next + 1 },
    send: { edit, commands, grip },
  };
}

/** `edit` を、いまの `project` に送る Command。もう未確定でない・見ていた音のものでないなら null。 */
export function commandsNow(hand: Hand, edit: Edit, project: Project): readonly SentCommand[] | null {
  const params = edit.values.map(({ param }) => param);
  const waiting = hand.edits.some(({ id }) => id === edit.id) && stillOn(edit.held, params, project);
  return waiting ? settingValues(project, edit) : null;
}

/** 掴んでいるもの (`grip` のドラッグ) への出来事。 */
function turning(hand: Hand, event: Exclude<TurnEvent, { kind: "press" }>): Step {
  const { drag } = hand;
  if (drag?.grip !== event.grip) return quiet(hand);
  const { held, deferred } = drag;
  const dropped = { ...hand, drag: null };
  if (event.kind === "move") {
    const next = turned(drag, event.pointer, event.fine);
    const kept = { ...hand, drag: next };
    return !deferred && changed(drag, next) ? edited(kept, held, next.axes, next.grip) : quiet(kept);
  }
  const back = undone(drag);
  const same = drag.lined.length === 0 ? !changed(drag, back) : !drag.stirred;
  if (event.kind === "gone" || same) return quiet(dropped);
  // 離すまで送らないものは、離したときに 1 度だけ送り、やめたら何も送らない。ほかは、やめたときに、掴む前の値を送る。
  if (deferred) return event.kind === "release" ? edited(dropped, held, drag.axes, drag.grip) : quiet(dropped);
  if (event.kind === "release") return quiet(dropped);
  // 線が動かしていた値は、しまってある値を戻してから、線に返す。
  const { hand: after, send } = edited(dropped, held, back.axes, back.grip);
  return { hand: after, send: send && { ...send, back: drag.lined } };
}

/** 答えを待っている値は、もう手のもの。 */
export const waitsFor = ({ edits }: Hand, owner: Held["owner"], param: KnobParam) =>
  dependents(touchesOf(owner, [param]), edits).length > 0;

/** `held` の `params` を、線が動かしていれば、いま鳴っている値にしたもの。値を 1 刻み動かすときの元。 */
export function withHeard(
  hand: Hand,
  project: Project,
  { held: { owner }, params }: { held: Held; params: readonly KnobParam[] },
  under: Under,
) {
  const values = params.flatMap((param) => {
    const own = waitsFor(hand, owner, param) ? null : under(owner, param);
    return own === null ? [] : [{ param, value: own.value }];
  });
  return withValues(project, values.length === 0 ? [] : [{ owner, values }]);
}

/** 掴む。始まりの値は、画面に出ている値。もう何か掴んでいれば、何もしない。 */
function pressed(
  hand: Hand,
  { grip, held, params, pointer }: Extract<TurnEvent, { kind: "press" }>,
  under: Under,
): Hand {
  if (hand.seen === null || hand.drag !== null || !stillOn(held, params, hand.seen.project)) return hand;
  const found = findKnobs(withHand(hand, hand.seen.project), held.owner);
  if (found === null) return hand;
  const lined = (param: KnobParam) => (waitsFor(hand, held.owner, param) ? null : under(held.owner, param));
  return { ...hand, drag: grab(grip, held, found, params, pointer, lined) };
}

/** 掴んでいる値を、`before` と `after` のあいだで、だれかが変えたか。 */
function moved(drag: Turn, before: View, after: View): boolean {
  const [was, is] = [findKnobs(before.project, drag.held.owner), findKnobs(after.project, drag.held.owner)];
  if (was === null || is === null) return true;
  return drag.axes.some(({ param }) => was.read(param) !== is.read(param));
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
  const alive = (held: Held, values: readonly { param: KnobParam }[]) =>
    isThere(view.project, held.owner) &&
    stillOn(
      held,
      values.map(({ param }) => param),
      view.project,
    );
  return {
    ...hand,
    seen: view,
    edits: others ? [] : hand.edits.filter(({ held, values }) => alive(held, values)),
    drag: drag === null || ended || !alive(drag.held, drag.axes) ? null : drag,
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
export function step(hand: Hand, event: HandEvent, under: Under = () => null): Step {
  switch (event.kind) {
    case "press":
      return quiet(pressed(hand, event, under));
    case "move":
    case "release":
    case "gone":
    case "cancel":
      return turning(hand, event);
    case "set": {
      // 掴んでいる値を、ほかの操作で決めたら、あとの操作が勝つ。
      const touches = touchesOf(
        event.held.owner,
        event.values.map(({ param }) => param),
      );
      const over = hand.drag !== null && dependents(touches, [heldBy(hand.drag)]).length > 0;
      return edited(over ? { ...hand, drag: null } : hand, event.held, event.values, null);
    }
    case "delivered":
      return quiet(delivered(hand, event.edit, event.delivery));
    case "foreign":
      return quiet(arrive(hand, event.view, "foreign"));
    case "opened":
      if (hand.seen === null || isNewer(event.view, hand.seen)) return quiet(arrive(hand, event.view, "foreign"));
      return quiet({ ...hand, seen: completed(hand.seen, event.view) });
    default:
      return event satisfies never;
  }
}
