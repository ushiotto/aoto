import type { ReactNode } from "react";
import { scaleClipLength, type ClipTarget } from "../logic/rollDrag";
import { placementIn } from "../logic/clips";
import { chosenText } from "../logic/noteChoice";
import type { Clip, Project, Track } from "../types";
import type { Action } from "../logic/action";
import { FollowControls } from "./FollowControls";
import { ClipLaunch, ClipPlace, PlaceFades, PlaceOffset } from "./ClipLaunch";
import { QuantizeControls, type NoteTools } from "./QuantizeControls";
import { OpButton } from "./OpButton";

export type { NoteTools } from "./QuantizeControls";

interface Props {
  project: Project;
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
export function ClipBar({ project, track, clip, target, info, notes, run, children, erase }: Props) {
  // 曲の配置には、起動の設定も、起動のあとも無い。消す・動かすのは、曲の上のこと。
  const own = placementIn(track, clip.id);
  const isPlaced = own !== undefined;
  // 長さは中身の 1 周のもの。曲の絵は変わらないので、そう言う。
  const lengthTitle = isPlaced ? "繰り返す中身の長さを変えます。曲の中の始まりと終わりは動きません。" : undefined;
  const rest = (
    <>
      {own ? <PlaceOffset track={track} own={own} run={run} /> : <ClipLaunch clip={clip} target={target} run={run} />}
      {own && <PlaceFades track={track} own={own} run={run} />}
      {children}
      <OpButton
        operation="clip_length"
        title={lengthTitle}
        onClick={() => {
          run(scaleClipLength(target, 0.5));
        }}
      >
        長さ ÷2
      </OpButton>
      <OpButton
        operation="clip_length"
        title={lengthTitle}
        onClick={() => {
          run(scaleClipLength(target, 2));
        }}
      >
        長さ ×2
      </OpButton>
      {erase}
      {!isPlaced && <ClipPlace project={project} target={target} run={run} />}
    </>
  );
  const body = notes ? (
    <QuantizeControls {...notes} target={target} run={run}>
      {rest}
    </QuantizeControls>
  ) : (
    rest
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
      {isPlaced ? (
        body
      ) : (
        <FollowControls track={track} clip={clip} target={target} run={run}>
          {body}
        </FollowControls>
      )}
    </div>
  );
}
