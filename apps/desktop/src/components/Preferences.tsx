import { useId } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { shortcutOf } from "../logic/keyHelp";
import {
  bufferChange,
  bufferOptions,
  chosenValues,
  deviceChange,
  deviceOptions,
  followChange,
  followsDefault,
  pairChange,
  pairLocked,
  pairOptions,
  rateChange,
  rateOptions,
  type AudioSeen,
  type Option,
} from "../logic/audio";
import { isSilent, lastEventText, listErrorText, stateText, warningTexts } from "../logic/audioText";
import type { AudioChange } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  audio: AudioSeen;
  /** 音声の設定を変える。CLI の `aoto --live audio-set …` と同じ操作。変えるものが無ければ (null)、何もしない。 */
  setAudio: (change: AudioChange | null) => void;
  /** 音声の流れを開き直す。CLI の `aoto --live audio-restart` と同じ操作。 */
  restartAudio: () => void;
  close: () => void;
}

interface PickProps {
  label: string;
  value: string;
  options: readonly Option[];
  onPick: (value: string) => void;
  /** 選べない理由。あれば、欄を無効にして、横に出す。 */
  locked?: string | null;
}

/** 設定を 1 つ選ぶ項目。 */
function Pick({ label, value, options, onPick, locked = null }: PickProps) {
  const reason = useId();
  return (
    <label>
      <span className="dim">{label}</span>
      <select
        aria-label={label}
        value={value}
        disabled={locked !== null}
        aria-describedby={locked === null ? undefined : reason}
        onChange={(e) => {
          onPick(e.target.value);
        }}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      {locked !== null && (
        <span id={reason} className="dim">
          {locked}
        </span>
      )}
    </label>
  );
}

/**
 * 音声の設定: 出力デバイス、既定についていくか、サンプルレート、バッファ、出力チャンネルの組、いまの状態、開き直し。
 * どの操作も、依頼 1 つ (`aoto --live audio-set …` / `audio-restart`)。設定は、いつも 4 項目とも送る (src/logic/audio.ts)。
 * プロジェクトには入らない。
 */
export function Preferences({ audio, setAudio, restartAudio, close }: Props) {
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  const { status } = audio;
  const chosen = chosenValues(audio);
  const follows = status !== null && followsDefault(status);
  const last = lastEventText(status);
  const state = stateText(status, audio.statusError);
  const unlisted = listErrorText(audio);
  return (
    <section className="prefs" aria-label="音声の設定" {...target}>
      <div className="prefs-row">
        <strong>Audio</strong>
        <Pick
          label="出力デバイス"
          value={chosen.device}
          options={deviceOptions(audio)}
          onPick={(id) => {
            setAudio(deviceChange(audio, id));
          }}
        />
        <OpButton
          operation="audio_follow"
          className={follows ? "on" : undefined}
          aria-pressed={follows}
          title="システムの既定の出力が替わったら、そちらへ移る"
          onClick={() => {
            setAudio(followChange(audio));
          }}
        >
          既定についていく
        </OpButton>
        <Pick
          label="サンプルレート"
          value={chosen.rate}
          options={rateOptions(audio)}
          onPick={(value) => {
            setAudio(rateChange(audio, value));
          }}
        />
        <Pick
          label="バッファ"
          value={chosen.buffer}
          options={bufferOptions(audio)}
          onPick={(value) => {
            setAudio(bufferChange(audio, value));
          }}
        />
        <Pick
          label="出力チャンネル"
          value={chosen.pair}
          options={pairOptions(audio)}
          locked={pairLocked(audio)}
          onPick={(value) => {
            setAudio(pairChange(audio, value));
          }}
        />
        <span className="spacer" />
        <OpButton operation="audio_restart" title="音声の流れを開き直す" onClick={restartAudio}>
          Restart
        </OpButton>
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
