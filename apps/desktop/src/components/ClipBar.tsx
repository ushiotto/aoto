import type { ReactNode } from "react";
import {
  CLIP_QUANTIZE_LABELS,
  CLIP_QUANTIZES,
  clipQuantizeOf,
  MODE_LABELS,
  MODES,
  setClipMode,
  setClipQuantize,
} from "../logic/launch";
import { clearClip, scaleClipLength, type ClipTarget } from "../logic/rollDrag";
import { chosenText } from "../logic/noteChoice";
import type { Clip, Track } from "../types";
import type { Action } from "../logic/action";
import { Choice } from "./Choice";
import { FollowControls } from "./FollowControls";
import { QuantizeControls, type NoteTools } from "./QuantizeControls";
import { OpButton } from "./OpButton";

export type { NoteTools } from "./QuantizeControls";

interface Props {
  track: Track;
  clip: Clip;
  target: ClipTarget;
  /** 名前のうしろの、中身の説明。 */
  info: string;
  /** ノートのクリップだけが渡す: 選んだ数と、そろえる欄。 */
  notes?: NoteTools;
  run: (action: Action) => void;
  /** 中身の見え方を変えるボタン。 */
  children?: ReactNode;
  /** 中身を消すボタン。 */
  erase?: ReactNode;
}

/** 開いているクリップの上の帯: 名前、フォローアクションの欄、起動の設定、長さ・消去のボタン。どの中身のクリップにもある。 */
export function ClipBar({ track, clip, target, info, notes, run, children, erase }: Props) {
  const rest = (
    <>
      <div className="launch">
        <span className="dim">境界</span>
        <Choice
          label="このクリップの起動が待つ境界"
          value={clipQuantizeOf(clip.launch)}
          options={CLIP_QUANTIZES}
          labels={CLIP_QUANTIZE_LABELS}
          onChange={(quantize) => {
            run(setClipQuantize(target, quantize));
          }}
        />
        <span className="dim">再起動</span>
        <Choice
          label="鳴っているときの起動"
          value={clip.launch.mode}
          options={MODES}
          labels={MODE_LABELS}
          onChange={(mode) => {
            run(setClipMode(target, mode));
          }}
        />
      </div>
      {children}
      <OpButton
        operation="clip_length"
        onClick={() => {
          run(scaleClipLength(target, 0.5));
        }}
      >
        長さ ÷2
      </OpButton>
      <OpButton
        operation="clip_length"
        onClick={() => {
          run(scaleClipLength(target, 2));
        }}
      >
        長さ ×2
      </OpButton>
      {erase}
      <OpButton
        operation="clip_clear"
        onClick={() => {
          run(clearClip(target));
        }}
      >
        クリップ削除
      </OpButton>
    </>
  );
  return (
    <div className="roll-bar">
      <strong className="fit" title={`${track.name} › ${clip.name}`}>
        {track.name} › {clip.name}
      </strong>
      <span className="dim fit" title={info}>
        {info}
      </span>
      {notes && <output>{chosenText(notes.choice)}</output>}
      <div className="spacer" />
      <FollowControls track={track} clip={clip} target={target} run={run}>
        {notes ? (
          <QuantizeControls {...notes} target={target} run={run}>
            {rest}
          </QuantizeControls>
        ) : (
          rest
        )}
      </FollowControls>
    </div>
  );
}
