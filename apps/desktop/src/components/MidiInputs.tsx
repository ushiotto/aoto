import { useMidiStatus, type Midi } from "../hooks/useMidi";
import { activityText, allChange, isChosen, midiNotice, portChange } from "../logic/midi";
import { OpButton } from "./OpButton";

/**
 * MIDI の入力: すべて使うか、どれを使うかと、届いているもの。どの操作も、依頼 1 つ (`aoto --live midi-set …`)。
 * 弾いた音が鳴るのは、対象にしたトラック (トラックの R)。
 */
export function MidiInputs({ midi }: { midi: Midi }) {
  const { status, error } = useMidiStatus(midi);
  const { set } = midi;
  const notice = midiNotice(status, error);
  return (
    <section className="midi-inputs" aria-label="MIDI の入力">
      {status !== null && (
        <OpButton
          operation="midi_all"
          className={status.inputs === "all" ? "on" : undefined}
          aria-pressed={status.inputs === "all"}
          title="つながっている入力を、あとからつないだものも、すべて使う"
          onClick={() => {
            set(allChange);
          }}
        >
          すべて使う
        </OpButton>
      )}
      {status?.ports.map((port) => (
        <span key={port.id} className="midi-port">
          <OpButton
            operation="midi_port"
            className={isChosen(status, port.id) ? "on" : undefined}
            aria-pressed={isChosen(status, port.id)}
            title={`${port.name} を使う・使わない (R を入れたトラックで鳴る)`}
            onClick={() => {
              set(portChange(port.id));
            }}
          >
            {port.name}
          </OpButton>
          <span className={port.state === "missing" || port.state === "failed" ? "error" : "dim"}>
            {activityText(port)}
          </span>
        </span>
      ))}
      {notice !== null && <span className={notice.error ? "error" : "dim"}>{notice.text}</span>}
    </section>
  );
}
