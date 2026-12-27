// つまみの動きを、エンベロープに書くための依頼 (`touch`)。書くことになっているあいだだけ、値の書き換えの依頼を、これにする。
// 書くのはアプリ。ここは、いつ、どの値だったかと、掴んでいるかを添えるだけ (crates/aoto-app/src/writing.rs)。
import type { FailureKind, HandGrip, HandMove, Request, View } from "../types";
import type { SentCommand } from "./action";
import type { Built, Delivery } from "./outbox";

/** つまみの動きを書くことになっているか。 */
export const isWriting = (view: Pick<View, "playhead"> | null): boolean => view?.playhead.writing?.armed === true;

/** 覚えておく動きの数。超えたら、間引く ({@link thinned})。 */
const TRAIL_MAX = 1024;

/** ある時刻の、つまみの値 (Command と同じ順)。 */
export interface Moved {
  at: number;
  values: readonly number[];
}

/**
 * 動きを、半分より少なくする。続いた動きを短い組に分け、組ごとに、どの値も、いちばん小さいときと、いちばん大きいときと、最後を残す:
 * どんな行き来も、届いた端まで残る。触り始めたときは、必ず残す。
 */
export function thinned(moves: readonly Moved[]): readonly Moved[] {
  const [first, ...rest] = moves;
  if (first === undefined) return moves;
  const size = 2 * (2 * first.values.length + 1);
  const kept = rest.flatMap((_move, start) => {
    if (start % size !== 0) return [];
    const group = rest.slice(start, start + size);
    const ends = first.values.flatMap((_, axis) => {
      const byValue = group.toSorted((a, b) => (a.values[axis] ?? 0) - (b.values[axis] ?? 0));
      return [byValue.at(0), byValue.at(-1)];
    });
    const chosen = new Set([...ends, group.at(-1)]);
    return group.filter((move) => chosen.has(move));
  });
  return [first, ...kept];
}

/** トラックのつまみの値を決める Command なら、その値。 */
function turnedTo(command: SentCommand): number | null {
  if (command.type === "send_set") return command.level_db;
  const turns = command.type === "device_set_param" || command.type === "track_set_mix";
  return turns && typeof command.value === "number" ? command.value : null;
}

/** `commands` が、すべて数のつまみなら、その値。 */
function valuesOf(commands: readonly SentCommand[]): readonly number[] {
  const values = commands.flatMap((command) => turnedTo(command) ?? []);
  return values.length === commands.length ? values : [];
}

/** `request` に、いつ・どの値だったか (`moves`) と、掴んでいるか (`grip`) を添える。合言葉の無い依頼と、送らないものは、そのまま。 */
function touching<T extends Request | null>(request: T, grip: HandGrip, moves: readonly HandMove[]): T | Request {
  if (request === null || (request.op !== "dispatch" && request.op !== "batch")) return request;
  const { gesture, expected_document: document, expected_revision: revision } = request;
  if (gesture === undefined || moves.length === 0) return request;
  return {
    op: "touch",
    gesture,
    grip,
    commands: request.op === "batch" ? request.commands : [request.command],
    moves: [...moves],
    ...(document === undefined ? {} : { expected_document: document }),
    ...(revision === undefined ? {} : { expected_revision: revision }),
  };
}

/** 合言葉 `gesture` の手が、`at` に放した。revision は前提にしない: 何が変わっていても、放したことに変わりはない。 */
const letGoRequest = ({ key: gesture, at, document }: LetGo): Request => ({
  op: "touch",
  gesture,
  grip: { type: "released", at },
  commands: [],
  moves: [],
  expected_document: document,
});

/** 1 度だけ動かした手 (1 刻み) の依頼。`at` に、いまの値になった。 */
export function touchedOnce(request: Request | null, base: View, at: number, commands: readonly SentCommand[]) {
  const moves = valuesOf(commands).map((value, index) => ({ command: index + 1, at, value }));
  return isWriting(base) ? touching(request, { type: "loose" }, moves) : request;
}

/** 掴んで (か、続けて) 動かしている手。送るまでに通った値と、放したことを伝えたかを、合言葉ごとに覚えておく。 */
export interface Touches {
  /** 合言葉 `key` の手が、`at` に `commands` の値にした。`grip` は、掴んでいるドラッグの名前。 */
  moved: (key: string, grip: string | null, at: number, commands: readonly SentCommand[]) => void;
  /** `key` の値を送る依頼に、まだ送っていない動きを添える。添えた動きは、忘れる。 */
  told: (request: Request | null, base: View, key: string) => Request | null;
  /** `key` の値を送る依頼 1 つの行く末が決まった。作られないまま列から除かれた依頼も、ここへ来る。 */
  settled: (key: string) => void;
  /**
   * いま掴んでいるドラッグは `dragging`。放したことを、これから伝えるもの: 動きを伝えてあって、もう掴んでいないもの。前に伝えようとして、
   * 確かな答えの無かったものも、もう 1 度。
   */
  released: (dragging: string | undefined, at: number) => readonly LetGo[];
  /** 放したことを伝える依頼 1 つの行く末。`known` なら、アプリはもう知っている (か、もう関係がない)。違えば、次の機会に伝え直す。 */
  reached: (ended: LetGo, known: boolean) => void;
}

/** 放したことを伝える依頼の材料。 */
export interface LetGo {
  key: string;
  at: number;
  /** 掴んでいた文書。 */
  document: View["document"];
}

/** 手 1 つ。 */
interface Touching {
  key: string;
  grip: string | null;
  moves: readonly Moved[];
  /** 掴んでいると伝えた文書。伝えていなければ、放したことも伝えない。 */
  told: View["document"] | null;
  /** 行く末の決まっていない依頼の数。 */
  waiting: number;
  /** 放した時刻。伝えるのは、待っている動きを送ったあとでも、放したのは、このとき。 */
  let_go: number | null;
}

/**
 * 送る列は、同じジェスチャーの未送信の値を最新のものに入れ替えるので、途中の値は、ここに残す。
 *
 * 動きを持っているのは、それを送る依頼が待っているあいだだけ: 前の依頼が断られて、送るはずの依頼が列から除かれたら、もう掴んでいない手の
 * 動きは捨てる。放したことは、それでも必ず伝える: 確かな答えがあるまで、忘れない。
 */
export function createTouches(): Touches {
  let hands: readonly Touching[] = [];
  /** 放したことを、アプリがまだ知らないかもしれないもの。`asking` は、伝えて、答えを待っているもの。 */
  let leaving: readonly LetGo[] = [];
  let asking: readonly LetGo[] = [];
  const put = (hand: Touching) => {
    hands = [...hands.filter(({ key }) => key !== hand.key), hand];
  };
  return {
    moved(key, grip, at, commands) {
      const own = hands.find((hand) => hand.key === key);
      const before = own?.moves ?? [];
      const kept = before.length < TRAIL_MAX ? before : thinned(before);
      const moves = [...kept, { at, values: valuesOf(commands) }];
      put({ key, grip, moves, told: own?.told ?? null, waiting: (own?.waiting ?? 0) + 1, let_go: null });
    },
    told(request, base, key) {
      const own = hands.find((hand) => hand.key === key);
      if (own === undefined) return request;
      const sent = request !== null && isWriting(base);
      put({ ...own, moves: [], told: sent && own.grip !== null ? base.document : own.told });
      if (!sent) return request;
      const each = own.moves.flatMap(({ at, values }) =>
        values.map((value, index) => ({ command: index + 1, at, value })),
      );
      return touching(request, { type: own.grip === null ? "loose" : "held" }, each);
    },
    settled(key) {
      hands = hands
        .map((hand) => (hand.key === key ? { ...hand, waiting: hand.waiting - 1 } : hand))
        // 掴んでいない手 (キー、1 刻み) は、放したことを伝えない。送り終えたら、忘れてよい。
        .filter(({ grip, waiting }) => grip !== null || waiting > 0);
    },
    released(dragging, at) {
      hands = hands.map((hand) =>
        hand.grip === null || hand.grip === dragging ? hand : { ...hand, let_go: hand.let_go ?? at },
      );
      const over = hands.filter(({ let_go: when, waiting }) => when !== null && waiting === 0);
      hands = hands.filter((hand) => !over.includes(hand));
      const fresh = over.flatMap(({ key, told, let_go: when }) =>
        told !== null && when !== null ? [{ key, at: when, document: told }] : [],
      );
      leaving = [...leaving, ...fresh];
      const again = leaving.filter((ended) => !asking.includes(ended));
      asking = [...asking, ...again];
      return again;
    },
    reached(ended, known) {
      asking = asking.filter((own) => own !== ended);
      if (known) leaving = leaving.filter((own) => own !== ended);
    },
  };
}

/** 依頼が実行されたか分からないか、もう 1 度頼めば通るかもしれない断り。 */
const UNSURE: ReadonlySet<FailureKind> = new Set(["stale", "outcome_unknown", "timeout", "busy", "quitting"]);

/** アプリが、依頼を受け取って、確かに答えたか。 */
const isAnswered = (delivery: Delivery): boolean =>
  delivery.sent && (delivery.outcome.ok || !UNSURE.has(delivery.outcome.refusal.kind));

/** 依頼を列に並べて、行く末を待つ。 */
type Send = (build: (base: View) => Built) => Promise<Delivery>;

/**
 * 放したことを伝える。返すのは、アプリがもう知っているか (か、もう関係がないか: 別の文書になった、書かないことになった)。
 * 前の依頼が断られて、作られないまま列から除かれたら、並べ直す。伝えなければ、アプリは、まだ掴んでいると思っている。
 */
async function tellOf(ended: LetGo, send: Send): Promise<boolean> {
  const built: Built[] = [];
  const delivery = await send((base) => {
    const matters = isWriting(base) && base.document === ended.document;
    const request = matters ? letGoRequest(ended) : "nothing";
    built.push(request);
    return request;
  });
  if (built.length === 0) return tellOf(ended, send);
  return built.includes("nothing") || isAnswered(delivery);
}

/** `ended` の手を放したことを、1 つずつ伝える。 */
export function tellAll(ended: readonly LetGo[], send: Send, reached: Touches["reached"]) {
  const tell = async (one: LetGo) => {
    reached(one, await tellOf(one, send));
  };
  for (const one of ended) void tell(one);
}

/** `request` が、線の編集だけか。 */
const onlyDraws = (request: Request): boolean => {
  if (request.op === "dispatch") return request.command.type === "envelope_set";
  return request.op === "batch" && request.commands.every(({ type }) => type === "envelope_set");
};

/** `request` は、合言葉 `key` の手の動きを、アプリが書いた線か。自分の操作の続きなので、掴んだものを放さない。 */
export const isOwnLine = (request: Request | undefined, key: string | undefined): request is Request => {
  if (request === undefined || key === undefined) return false;
  return "gesture" in request && request.gesture === key && onlyDraws(request);
};
