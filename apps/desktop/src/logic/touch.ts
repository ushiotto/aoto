// つまみの動きを、エンベロープに書くための依頼 (`touch`)。書くことになっているあいだだけ、値の書き換えの依頼を、これにする。
// 書くのはアプリ。ここは、いつ、どの値だったかと、掴んでいるかを添えるだけ (crates/aoto-app/src/writing.rs)。
import type { HandGrip, HandMove, Request, View } from "../types";
import type { SentCommand } from "./action";
import type { Built } from "./outbox";

/** つまみの動きを書くことになっているか。 */
export const isWriting = (view: Pick<View, "playhead"> | null): boolean => view?.playhead.writing?.armed === true;

/** 覚えておく動きの数。超えたら、1 つおきに間引く。 */
const TRAIL_MAX = 1024;

/** ある時刻の、つまみの値 (Command と同じ順)。 */
interface Moved {
  at: number;
  values: readonly number[];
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
const letGoRequest = (base: Pick<View, "document">, { key: gesture, at }: LetGo): Request => ({
  op: "touch",
  gesture,
  grip: { type: "released", at },
  commands: [],
  moves: [],
  expected_document: base.document,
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
  /** いま掴んでいるドラッグは `dragging`。放したことを、これから伝えるもの: 動きを伝えてあって、もう掴んでいないもの。 */
  released: (dragging: string | undefined, at: number) => readonly LetGo[];
}

/** 放したことを伝える依頼の材料。 */
export interface LetGo {
  key: string;
  at: number;
}

/** 手 1 つ。 */
interface Touching {
  key: string;
  grip: string | null;
  moves: readonly Moved[];
  /** 掴んでいると伝えたか。伝えていなければ、放したことも伝えない。 */
  told: boolean;
  /** 行く末の決まっていない依頼の数。 */
  waiting: number;
  /** 放した時刻。伝えるのは、待っている動きを送ったあとでも、放したのは、このとき。 */
  let_go: number | null;
}

/**
 * 送る列は、同じジェスチャーの未送信の値を最新のものに入れ替えるので、途中の値は、ここに残す。
 *
 * 動きを持っているのは、それを送る依頼が待っているあいだだけ: 前の依頼が断られて、送るはずの依頼が列から除かれたら、もう掴んでいない手の
 * 動きは捨てる。放したことは、それでも必ず伝える。
 */
export function createTouches(): Touches {
  let hands: readonly Touching[] = [];
  const put = (hand: Touching) => {
    hands = [...hands.filter(({ key }) => key !== hand.key), hand];
  };
  return {
    moved(key, grip, at, commands) {
      const own = hands.find((hand) => hand.key === key);
      const before = own?.moves ?? [];
      const kept = before.length < TRAIL_MAX ? before : before.filter((_, index) => index % 2 === 0);
      const moves = [...kept, { at, values: valuesOf(commands) }];
      put({ key, grip, moves, told: own?.told ?? false, waiting: (own?.waiting ?? 0) + 1, let_go: null });
    },
    told(request, base, key) {
      const own = hands.find((hand) => hand.key === key);
      if (own === undefined) return request;
      const sent = request !== null && isWriting(base);
      put({ ...own, moves: [], told: own.told || (sent && own.grip !== null) });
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
      return over.flatMap(({ key, told, let_go: when }) => (told && when !== null ? [{ key, at: when }] : []));
    },
  };
}

/** 依頼を列に並べて、行く末を待つ。 */
type Send = (build: (base: View) => Built) => Promise<void>;

/**
 * 放したことを伝える。前の依頼が断られて、作られないまま列から除かれたら、並べ直す: 伝えなければ、アプリは、まだ掴んでいると思っている。
 */
async function tellOf(ended: LetGo, send: Send): Promise<void> {
  const reached = new Set<LetGo>();
  await send((base) => {
    reached.add(ended);
    return isWriting(base) ? letGoRequest(base, ended) : "nothing";
  });
  if (reached.size === 0) await tellOf(ended, send);
}

/** `ended` の手を放したことを、1 つずつ伝える。 */
export function tellAll(ended: readonly LetGo[], send: Send) {
  for (const one of ended) void tellOf(one, send);
}

/** `request` は、合言葉 `key` の手の動きを、アプリが書いた線か。自分の操作の続きなので、掴んだものを放さない。 */
export const isOwnLine = (request: Request | undefined, key: string | undefined): request is Request =>
  request?.op === "dispatch" &&
  request.command.type === "envelope_set" &&
  request.gesture !== undefined &&
  request.gesture === key;
