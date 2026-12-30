import { useState } from "react";
import { pickMidiFileToSave } from "../api";
import { launched } from "../logic/launching";
import { midiName, writtenNews, type MidiNews } from "../logic/midiFile";
import { whyNot } from "../logic/refusal";
import type { MidiWhat, View } from "../types";
import type { DocumentSession } from "./useDocumentSession";
import { useLatest } from "./useLatest";
import { useOnce } from "./useOnce";

/** クリップか曲のノートを、MIDI ファイルに書く操作。依頼 1 つ (`aoto --live midi-export`)。 */
export interface MidiExportActions {
  /** 保存先を選んで書く。`name` は、はじめに見せるファイルの名前のもと。始まったら、ダイアログを閉じる。 */
  start: (what: MidiWhat, name: string, seen: View) => void;
  /** 始められなかった理由。 */
  problem: string | null;
  /** 前の理由を消す。 */
  clear: () => void;
}

interface Wiring extends Pick<DocumentSession, "send"> {
  /** いま描かれている文書。 */
  document: View["document"] | null;
  /** 音の書き出しのダイアログを閉じる。 */
  close: () => void;
  tell: (news: MidiNews, document: View["document"]) => void;
}

export function useMidiExport({ send, document, close, tell }: Wiring): MidiExportActions {
  const [problem, setProblem] = useState<string | null>(null);
  const once = useOnce(setProblem);
  const { read: current } = useLatest(document);
  const start = (what: MidiWhat, name: string, seen: View) => {
    once(async () => {
      const out = await pickMidiFileToSave(midiName(name));
      if (out === null) return;
      await launched(
        // 尋ねているあいだに、別の文書に替わっていたら、送らない。
        (begun) =>
          send(() => (current() === seen.document ? { op: "midi_export", order: { out, what } } : null), false, begun),
        {
          begun: close,
          refused: (delivery) => {
            setProblem(whyNot(delivery));
          },
          ended: (delivery) => {
            const written = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.midi_written : undefined;
            if (written !== undefined) tell(writtenNews(out, written), seen.document);
          },
        },
      );
    });
  };
  const clear = () => {
    setProblem(null);
  };
  return { start, problem, clear };
}
