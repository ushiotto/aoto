import type { MidiFiles } from "../hooks/useMidiFiles";
import type { View } from "../types";
import { JobNews } from "./JobNews";

/** MIDI ファイルの帯: 置いたか書いたかしたら、片づけるまで、数と、入らなかったもの。 */
export function MidiBar({ view, midi: { end, putAway } }: { view: View; midi: Pick<MidiFiles, "end" | "putAway"> }) {
  if (end === null || end.document !== view.document) return null;
  return (
    <section className="export-news" aria-label="MIDI ファイル">
      <JobNews
        {...end.news}
        title={end.news.text}
        close={{ operation: "midi_news_close", label: "MIDI ファイルの結果を片づける" }}
        putAway={putAway}
      />
    </section>
  );
}
