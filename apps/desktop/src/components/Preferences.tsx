import { useState } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { SendAside } from "../hooks/useMidi";
import type { AudioChoice, AudioSeen } from "../logic/audio";
import { isSilent, lastEventText, listErrorText, stateText, warningTexts } from "../logic/audioText";
import { shortcutOf } from "../logic/keyHelp";
import { AudioOutput } from "./AudioOutput";
import { MidiInputs } from "./MidiInputs";
import { OpButton } from "./OpButton";

interface Props {
  audio: AudioSeen;
  setAudio: (choice: AudioChoice) => void;
  restartAudio: () => void;
  /** MIDI の入力の設定を、ほかの依頼と同じ列で送る。 */
  send: SendAside;
  close: () => void;
}

/**
 * 音声の設定: 出力 ({@link AudioOutput}) と MIDI の入力 ({@link MidiInputs}) を、切り替えて見せる (並べると、最小の窓で
 * トラックの列が入りきらない)。その下に、音声のいまの状態。プロジェクトには入らない。
 */
export function Preferences({ audio, setAudio, restartAudio, send, close }: Props) {
  const [face, setFace] = useState<"audio" | "midi">("audio");
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  const { status } = audio;
  const last = lastEventText(status);
  const state = stateText(status, audio.statusError);
  const unlisted = listErrorText(audio);
  return (
    <section className="prefs" aria-label="音声の設定" {...target}>
      <div className="prefs-row">
        <OpButton
          operation="audio_open"
          className={face === "audio" ? "on" : undefined}
          aria-pressed={face === "audio"}
          title="音声の出力の設定を見せる"
          onClick={() => {
            setFace("audio");
          }}
        >
          Audio
        </OpButton>
        <OpButton
          operation="midi_open"
          className={face === "midi" ? "on" : undefined}
          aria-pressed={face === "midi"}
          title="MIDI の入力の設定と、届いているものを見せる"
          onClick={() => {
            setFace("midi");
          }}
        >
          MIDI
        </OpButton>
        {face === "audio" ? (
          <AudioOutput audio={audio} setAudio={setAudio} restartAudio={restartAudio} />
        ) : (
          <MidiInputs send={send} />
        )}
        <OpButton
          operation="preferences"
          aria-label="音声の設定を閉じる"
          title={`閉じる (Esc / ${shortcutOf("preferences")})`}
          onClick={close}
        >
          ×
        </OpButton>
      </div>
      <output className="prefs-row prefs-state">
        <span className={`fit ${isSilent(status) ? "error" : ""}`} title={state}>
          {state}
        </span>
        <span className="dim">xruns {status?.xruns ?? 0}</span>
        {unlisted !== null && (
          <span className="error fit" title={unlisted}>
            {unlisted}
          </span>
        )}
        {warningTexts(status).map((warning) => (
          <span key={warning} className="error fit" title={warning}>
            {warning}
          </span>
        ))}
        {last !== null && (
          <span className="dim fit" title={last}>
            {last}
          </span>
        )}
      </output>
    </section>
  );
}
