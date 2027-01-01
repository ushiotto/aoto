import { useCallback, useRef, useState } from "react";
import { pickMidiFile } from "../api";
import { firstPlaceable } from "../logic/midiFile";
import type { TempoPlace } from "../logic/midiTempos";
import { whyNot } from "../logic/refusal";
import type { Slot } from "../logic/slots";
import type { MidiListing, View } from "../types";
import type { DocumentSession } from "./useDocumentSession";

/** 選んだファイルと、読んだ中身 (読めるまでは null)。 */
export interface MidiSource {
  path: string;
  listing: MidiListing | null;
}

/** 選んだ、ファイルの中のトラックと、チャンネル (null なら、すべて)。どちらも 1 始まり。 */
export interface MidiChoice {
  from: number | null;
  channel: number | null;
  /** 途中のテンポの変化を置くところ。null なら、置かない。 */
  tempos: TempoPlace | null;
}

const FIRST: MidiChoice = { from: null, channel: null, tempos: null };

/** 選んだファイルと、その中で選んだところ。 */
export interface MidiSourceActions {
  source: MidiSource | null;
  choice: MidiChoice;
  choose: (change: Partial<MidiChoice>) => void;
  /** ファイルを選んで、`at` に置くダイアログを開く。 */
  ask: (at: Slot, seen: View) => void;
  /** 落ちたファイル `path` を、`at` に置くダイアログを開く。 */
  open: (at: Slot, path: string) => void;
}

interface Wiring extends Pick<DocumentSession, "read" | "send" | "failed"> {
  /** ダイアログの開け閉めを、画面の状態に伝える。 */
  place: (at: Slot | null) => void;
  /** 読めなかった理由 (null なら、消す)。 */
  setProblem: (why: string | null) => void;
}

/** MIDI ファイルを選んで読む。渡す関数は、作り直されないものであること (useCallback)。 */
export function useMidiSource({ read, send, failed, place, setProblem }: Wiring): MidiSourceActions {
  const [source, setSource] = useState<MidiSource | null>(null);
  const [choice, setChoice] = useState(FIRST);
  /** 何度めに開いたファイルか。待つあいだに別のファイルを開いたら、前の答えも、前の断りも捨てる。 */
  const opened = useRef(0);

  const load = useCallback(
    async (path: string, turn: number) => {
      const delivery = await send(() => ({ op: "midi_read", path }));
      if (opened.current !== turn) return;
      const listing = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.midi_listing : undefined;
      if (listing === undefined) {
        setProblem(whyNot(delivery));
        return;
      }
      setSource({ path, listing });
      setChoice({ ...FIRST, from: firstPlaceable(listing) });
    },
    [send, setProblem],
  );
  const open = useCallback(
    (at: Slot, path: string) => {
      setProblem(null);
      setChoice(FIRST);
      setSource({ path, listing: null });
      place(at);
      opened.current += 1;
      load(path, opened.current).catch((error: unknown) => {
        setProblem(String(error));
      });
    },
    [place, load, setProblem],
  );
  const ask = (at: Slot, seen: View) => {
    const pick = async () => {
      const path = await pickMidiFile();
      if (path === null) return;
      const now = await read();
      if (now?.document === seen.document) open(at, path);
      else failed("ファイルを選んでいるあいだに、別の文書に替わりました。何もしていません");
    };
    // ダイアログはまだ無いので、わけは下の帯に出す。
    pick().catch((error: unknown) => {
      failed(String(error));
    });
  };
  const choose = (change: Partial<MidiChoice>) => {
    setProblem(null);
    setChoice((now) => ({ ...now, ...change }));
  };
  return { source, choice, choose, ask, open };
}
