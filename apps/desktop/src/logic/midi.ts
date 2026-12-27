// MIDI の入力の設定の、依頼の組み立てと、画面に出す言葉。React にも Tauri にも依存しない。
import type { ScreenTarget } from "./mapTargets";
import type { DocumentId, MidiInputs, MidiMessage, MidiPort, MidiPortState, MidiStatus } from "../types";
import type { LearnRequest, OutsideRequest } from "./request";
import { noteName } from "./rollMath";

/** MIDI の入力の状態を読む。CLI の `aoto --live midi-status`。 */
export const MIDI_STATUS: OutsideRequest = { op: "midi_status" };

/** 使う入力を選ぶ。CLI の `aoto --live midi-set all|none|<ID>…`。 */
export const midiSet = (inputs: MidiInputs): OutsideRequest => ({ op: "midi_set", inputs });

/**
 * 次に動いたつまみ・パッドを `target` に割り当てる。null なら、待つのをやめる。CLI の `aoto --live midi-learn <TARGET|off>`。
 * `only` は、その番号 ({@link MidiStatus.learns}) の待ちのときだけ: ほかの誰かが待ち始めたものは、止めない。
 * 先は ID で指すので、前提は文書だけ (待っているあいだに、ほかの編集が入ってもよい)。
 */
export const midiLearn = (target: ScreenTarget | null, document: DocumentId, only?: number): LearnRequest => ({
  op: "midi_learn",
  target,
  ...(only === undefined ? {} : { only }),
  expected_document: document,
});

/** `midi-set` の引数。 */
export const inputWords = (inputs: MidiInputs): readonly string[] => {
  if (inputs === "all") return [inputs];
  return inputs.only.length === 0 ? ["none"] : inputs.only;
};

/** `midi-send` の引数 (16 進 2 桁)。 */
export const byteWords = (bytes: readonly number[]): string[] =>
  bytes.map((byte) => byte.toString(16).toUpperCase().padStart(2, "0"));

/** 届いた状態のうち、新しいほう (番号 `serial` で決まる): 依頼への答えと、アプリからの知らせは、起きた順に届くとは限らない。 */
export const newerMidi = (seen: MidiStatus | null, heard: MidiStatus | undefined): MidiStatus | null =>
  heard === undefined || (seen !== null && heard.serial < seen.serial) ? seen : heard;

/** 画面が知っている状態。まだ読めていなければ null。`error` は、読めなかった理由。 */
interface Seen {
  status: MidiStatus | null;
  error: string | null;
}
export interface MidiSeen {
  now: () => Seen;
  subscribe: (changed: () => void) => () => void;
  hear: (heard: MidiStatus | undefined) => void;
  fail: (error: string) => void;
}
/** 状態の置き場。見ている部品だけを描き直す。 */
export function createMidiSeen(): MidiSeen {
  let now: Seen = { status: null, error: null };
  const listeners = new Set<() => void>();
  const become = (next: Seen) => {
    now = next;
    for (const listener of Array.from(listeners)) listener();
  };
  return {
    now: () => now,
    subscribe(changed) {
      listeners.add(changed);
      return () => {
        listeners.delete(changed);
      };
    },
    hear(heard) {
      const status = newerMidi(now.status, heard);
      if (status !== now.status) become({ ...now, status });
    },
    fail(error) {
      become({ ...now, error });
    },
  };
}

/** 画面で選んだこと 1 つ。送る直前に、そのときの状態から、使う入力を作る。 */
export type MidiChoice = (status: MidiStatus) => MidiInputs;

/** 使う設定になっているか (つながっているか、開けたかによらない)。 */
export const isChosen = ({ inputs }: MidiStatus, id: string): boolean => inputs === "all" || inputs.only.includes(id);

/** 使う設定になっている入力の ID (いまの一覧のうち)。 */
const chosenIds = (status: MidiStatus): string[] =>
  status.ports.map(({ id }) => id).filter((id) => isChosen(status, id));

/** 「すべて使う」を切り替えた。切ったら、いまある入力だけを選んだ設定になる (あとからつないだものは、使わない)。 */
export const allChange: MidiChoice = (status) => (status.inputs === "all" ? { only: chosenIds(status) } : "all");

/** 入力 1 つを、使う・使わないに切り替えた。 */
export const portChange =
  (id: string): MidiChoice =>
  (status) => {
    const chosen = chosenIds(status);
    return { only: chosen.includes(id) ? chosen.filter((own) => own !== id) : [...chosen, id] };
  };

/** メッセージ 1 つ。チャンネルは、機器の表示と同じく 1 から数える。 */
export function messageText(message: MidiMessage): string {
  const channel = `ch${message.channel + 1}`;
  if (message.type === "control") return `${channel} CC${message.controller} ${message.value}`;
  if (message.type === "bend") return `${channel} bend ${message.value}`;
  const note = `${channel} ${noteName(message.key)}`;
  return message.type === "note_on" ? `${note} on ${message.velocity}` : `${note} off`;
}

const STATES: Readonly<Record<Exclude<MidiPortState, "open">, string>> = {
  off: "使わない",
  missing: "つながっていません",
  failed: "開けません",
};

/** 入力 1 つの、いまの様子: 開いていれば、届いた数と、最後のメッセージ。 */
export function activityText({ state, received, last }: MidiPort): string {
  if (state !== "open") return STATES[state];
  return last === null ? "まだ何も届いていません" : `${received} 件 · ${messageText(last)}`;
}

/** 入力が 1 つも出ていないとき・落としたとき・一覧を読めないときに、添える言葉。なければ null。 */
export function midiNotice(status: MidiStatus | null, unread: string | null): { text: string; error: boolean } | null {
  if (status === null) {
    return unread === null
      ? { text: "読み込み中…", error: false }
      : { text: `MIDI の状態を読めません: ${unread}`, error: true };
  }
  if (status.unavailable !== null) return { text: `入力の一覧を読めません: ${status.unavailable}`, error: true };
  if (status.lost > 0)
    return { text: `届くのが速すぎて ${status.lost} 件を落としました (音はすべて離しました)`, error: true };
  if (status.missed > 0)
    return { text: `割り当てたパッドが多すぎて、${status.missed} 回ぶんを落としました`, error: true };
  return status.ports.length === 0 ? { text: "MIDI の入力がつながっていません", error: false } : null;
}
