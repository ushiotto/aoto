import type { MidiSourceActions } from "../hooks/useMidiSource";
import { midiRow, midiTiming } from "../logic/midiFile";
import type { MidiListing, View } from "../types";
import { MidiTempos } from "./MidiTempos";
import { OpButton } from "./OpButton";
import { Pick } from "./Pick";

interface Props {
  view: View;
  listing: MidiListing;
  midi: MidiSourceActions;
}

const ALL = "all";

/** 読んだファイルのトラック (1 行に 1 つで、押すと選ぶ) と、チャンネル、ファイルのテンポと拍子、テンポを曲に置くか。 */
export function MidiTracks({ view, listing, midi: { choice, choose } }: Props) {
  const timing = midiTiming(listing, choice.tempos !== null);
  const channels = listing.tracks.find(({ number }) => number === choice.from)?.channels ?? [];
  return (
    <>
      {listing.tracks.length > 0 && (
        <ul className="midi-tracks" aria-label="ファイルのトラック">
          {listing.tracks.map((track) => {
            const { number, name, detail, notes } = midiRow(track);
            return (
              <li key={number}>
                <OpButton
                  operation="midi_track"
                  aria-pressed={number === choice.from}
                  onClick={() => {
                    choose({ from: number, channel: null });
                  }}
                >
                  <span className="dim">{number}</span>
                  <span className="fit" title={name}>
                    {name}
                  </span>
                  <span className="dim">{detail}</span>
                </OpButton>
                {notes.map((note) => (
                  <span key={note} className="midi-lost">
                    {note}
                  </span>
                ))}
              </li>
            );
          })}
        </ul>
      )}
      {listing.more > 0 && <p>ほかに、ノートのあるトラックが {listing.more} 個あります (ここには出しません)</p>}
      {channels.length > 1 && (
        <div className="export-row">
          <Pick
            label="チャンネル"
            value={choice.channel === null ? ALL : String(choice.channel)}
            options={[
              { value: ALL, label: "すべて" },
              ...channels.map((one) => ({ value: String(one), label: String(one) })),
            ]}
            onPick={(value) => {
              choose({ channel: value === ALL ? null : Number(value) });
            }}
          />
        </div>
      )}
      {timing !== null && <p className="dim">{timing}</p>}
      {listing.changes && <MidiTempos view={view} changes={listing.changes} midi={{ choice, choose }} />}
    </>
  );
}
