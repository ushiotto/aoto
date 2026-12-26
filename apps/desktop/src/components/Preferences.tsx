import { useState, type ReactNode } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { SendAside } from "../hooks/useMidi";
import type { AudioChoice, AudioSeen } from "../logic/audio";
import { isSilent, lastEventText, listErrorText, stateText, warningTexts } from "../logic/audioText";
import { shortcutOf } from "../logic/keyHelp";
import { AudioInput } from "./AudioInput";
import { AudioOutput } from "./AudioOutput";
import { MidiInputs } from "./MidiInputs";
import { OpButton } from "./OpButton";

interface Props {
  /** MIDI の割り当ての面 (文書の中のものなので、画面が渡す)。 */
  mappings: ReactNode;
  audio: AudioSeen;
  setAudio: (choice: AudioChoice) => void;
  restartAudio: () => void;
  /** 録ったテイクの一覧を開く。 */
  showTakes: () => void;
  /** MIDI の入力の設定を、ほかの依頼と同じ列で送る。 */
  send: SendAside;
  close: () => void;
}

/**
 * 音声の設定: 出力 ({@link AudioOutput}) と、録音の入力 ({@link AudioInput}) と、MIDI の入力 ({@link MidiInputs}) と MIDI の割り当て (src/components/Mappings.tsx) を、切り替えて見せる (並べると、最小の窓で
 * トラックの列が入りきらない)。その下に、音声のいまの状態。割り当てだけは、プロジェクトに入る。
 */
export function Preferences({ mappings, audio, setAudio, restartAudio, showTakes, send, close }: Props) {
  const [face, setFace] = useState<"audio" | "input" | "midi" | "map">("audio");
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  const { status } = audio;
  const last = lastEventText(status);
  const state = stateText(status, audio.statusError);
  const unlisted = listErrorText(audio);
  return (
    <section className="prefs" aria-label="音声の設定" {...target}>
      <div className="prefs-row">
        <div className="prefs-faces">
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
            operation="input_open"
            className={face === "input" ? "on" : undefined}
            aria-pressed={face === "input"}
            title="録音に使う入力の設定を見せる (選んでも、入力は開かない)"
            onClick={() => {
              setFace("input");
            }}
          >
            Input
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
          <OpButton
            operation="mapping_open"
            className={face === "map" ? "on" : undefined}
            aria-pressed={face === "map"}
            title="MIDI のつまみとパッドの割り当てを見せる"
            onClick={() => {
              setFace("map");
            }}
          >
            Map
          </OpButton>
        </div>
        {face === "audio" && <AudioOutput audio={audio} setAudio={setAudio} restartAudio={restartAudio} />}
        {face === "input" && <AudioInput audio={audio} setAudio={setAudio} showTakes={showTakes} />}
        {face === "midi" && <MidiInputs send={send} />}
        {face === "map" && mappings}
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
