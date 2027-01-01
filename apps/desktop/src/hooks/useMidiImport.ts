import { useCallback, useState } from "react";
import { launched } from "../logic/launching";
import { midiUnready, placedNews, type MidiNews } from "../logic/midiFile";
import { midiPlacing } from "../logic/midiPlace";
import { whyNot } from "../logic/refusal";
import type { Slot } from "../logic/slots";
import type { View } from "../types";
import type { DocumentSession } from "./useDocumentSession";
import { useMidiSource, type MidiSourceActions } from "./useMidiSource";
import { useOnce } from "./useOnce";

/** MIDI ファイルのトラックを、空のスロットに置く操作。読むのも置くのも、依頼 1 つずつ (`aoto --live midi-read` と `midi-import`)。 */
export interface MidiImportActions extends MidiSourceActions {
  /** 置くスロットを替える。 */
  aim: (at: Slot) => void;
  close: () => void;
  start: (at: Slot, seen: View) => void;
  /** 読めなかったか、置けなかった理由。 */
  problem: string | null;
}

interface Wiring extends Pick<DocumentSession, "read" | "sendFile" | "send" | "failed"> {
  /** ダイアログの開け閉めを、画面の状態に伝える。 */
  place: (at: Slot | null) => void;
  /** 置いたスロットを選ぶ: 置けたら、そのクリップが開く。 */
  select: DocumentSession["select"];
  /** 終わったことを、帯に出す。 */
  tell: (news: MidiNews, document: View["document"]) => void;
}

/** MIDI ファイルのトラックを置く操作。渡す関数は、作り直されないものであること (useCallback)。 */
export function useMidiImport({ read, sendFile, send, failed, place, select, tell }: Wiring): MidiImportActions {
  const [problem, setProblem] = useState<string | null>(null);
  const once = useOnce(setProblem);
  const picked = useMidiSource({ read, send, failed, place, setProblem });
  const { source, choice } = picked;

  const close = useCallback(() => {
    place(null);
  }, [place]);
  const aim = (at: Slot) => {
    setProblem(null);
    place(at);
  };
  const launch = async (at: Slot, seen: View, path: string, from: number) => {
    const now = await read();
    if (now === null) {
      setProblem("アプリの状態を読めませんでした。もう 1 度実行してください");
      return;
    }
    const placing = midiPlacing(path, { from, channel: choice.channel, tempos: choice.tempos }, at, { seen, now });
    if ("why" in placing) {
      setProblem(placing.why);
      return;
    }
    await launched((begun) => sendFile(now, placing.request, true, begun), {
      begun: () => {
        close();
        select(at);
      },
      refused: (delivery) => {
        setProblem(whyNot(delivery));
      },
      ended: (delivery) => {
        const placed = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.midi_placed : undefined;
        if (placed !== undefined) tell(placedNews(placed), seen.document);
      },
    });
  };
  const start = (at: Slot, seen: View) => {
    const { from, channel } = choice;
    if (!source?.listing || from === null || midiUnready(source.listing, from, channel) !== null) return;
    once(() => launch(at, seen, source.path, from));
  };
  return { ...picked, aim, close, start, problem };
}
