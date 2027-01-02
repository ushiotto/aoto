// キーの登録簿 (src/logic/keymap.ts) の行を作る: ファイルの操作と、キーの無い操作。
import type { Action } from "./action";
import type { FileAction } from "./fileRequests";
import type { Chord, CommandType, Operation, Produces } from "./keyPress";

export const TAB_THEN_ENTER = "Tab でボタンへ移り、Enter か Space";

/** 表の行。`Id` は、名前そのものの型: 部品が名乗れる操作 (`OperationId`) を、表から作るため。 */
type Row<Id extends string> = Operation & { id: Id };
/** キーの無い行。効く場所か、付けられない理由を、src/logic/keyPlaces.ts か keyRefused.ts に書くまで、型が通らない (src/logic/keymap.ts)。 */
export type Keyless<Id extends string> = Row<Id> & { chords: readonly [] };

export const file = <Id extends FileAction>(id: Id, label: string, chords: readonly Chord[]): Row<Id> => ({
  id,
  label,
  chords,
  areas: ["global"],
  repeat: false,
  typing: true,
  ...(id === "close" ? { fixed: "menu" } : {}),
  produces: { kind: "file", action: id },
});

/** アプリに Command を送る操作。 */
export type Sends = Extract<Produces, { kind: "actions" }>;

/** キーの無い操作。 */
const NO_KEY = { chords: [], areas: [], repeat: false } as const;

export const button = <Id extends string>(
  id: Id,
  label: string,
  commands: readonly CommandType[],
  action: Action,
): Keyless<Id> & { produces: Sends } => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "actions", commands, build: () => [action] },
});

/** キーを付けると、選んでいるものにすること。ボタンは、自分のものにする。 */
export const selected = <Id extends string>(
  id: Id,
  label: string,
  produces: Sends,
): Keyless<Id> & { produces: Sends } => ({
  id,
  label,
  ...NO_KEY,
  produces,
});

export const pointer = <Id extends string>(
  id: Id,
  label: string,
  commands: readonly CommandType[],
  how: string,
): Keyless<Id> => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "pointer", commands, how },
});

/** キーの無い、画面だけのボタン。`reason` は、CLI に同じ操作が無い理由。 */
export const screenOnly = <Id extends string>(
  id: Id,
  label: string,
  reason: string,
  how = TAB_THEN_ENTER,
): Keyless<Id> => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "ui", reason, how, build: () => null },
});

export const request = <Id extends string>(
  id: Id,
  label: string,
  ops: Extract<Produces, { kind: "request" }>["ops"],
  cli: string,
): Keyless<Id> => ({
  id,
  label,
  ...NO_KEY,
  produces: { kind: "request", ops, cli, how: TAB_THEN_ENTER },
});

export const POINTER_ONLY = "ポインターで位置を決める。キーボードからは CLI";
