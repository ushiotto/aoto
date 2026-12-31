import type { Action } from "../logic/action";
import { isNoteClip } from "../logic/clips";
import { beatsText, fadeName } from "../logic/songFade";
import { typeFade } from "../logic/songFadeEdit";
import type { PlacementSummary, Track } from "../types";
import { ValueInput } from "./TextFields";

interface Props {
  track: Track;
  own: PlacementSummary;
  run: (action: Action) => void;
}

const TITLE =
  "曲の中のこの配置の、始まりと終わりのフェードの長さ (拍)。くり返す中身でも、配置の全体に 1 度だけ効きます。足して、配置の長さまで。";

/** 曲の音の配置の、両端のフェードの欄。ノートの配置には無い。 */
export function PlaceFades({ track, own, run }: Props) {
  if (isNoteClip(own.clip)) return null;
  return (
    <span title={TITLE}>
      フェード{" "}
      {(["in", "out"] as const).map((side) => {
        const beats = side === "in" ? own.fade_in : own.fade_out;
        return (
          <label key={side}>
            {side === "in" ? "入り" : " 終わり"}{" "}
            <ValueInput
              on={`${own.clip.id}:${beats}`}
              label={`${fadeName(side)} (拍)`}
              value={beatsText(beats)}
              read={(typed) => {
                const alone = typeFade(track, own, side, typed);
                return (
                  alone &&
                  ((ends) => {
                    run({ alone, ...ends });
                  })
                );
              }}
            />
          </label>
        );
      })}{" "}
      拍
    </span>
  );
}
