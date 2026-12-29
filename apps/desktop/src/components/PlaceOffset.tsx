import type { Action } from "../logic/action";
import { offsetText, setOffset } from "../logic/songOffset";
import type { PlacementSummary, Track } from "../types";
import { ValueInput } from "./TextFields";

interface Props {
  track: Track;
  own: PlacementSummary;
  run: (action: Action) => void;
}

/** 曲の配置の、中身の始まりの欄。曲の中の始まりと終わりは動かない。 */
export function PlaceOffset({ track, own, run }: Props) {
  return (
    <label title="曲の中のこの配置の始まりで、中身の頭から何拍めを鳴らすか。曲の中の始まりと終わりは動きません。">
      ずらし{" "}
      <ValueInput
        on={`${own.clip.id}:${own.offset}`}
        label="中身の始まり (拍)"
        value={offsetText(own)}
        read={(typed) => {
          const alone = setOffset(track, own, typed);
          return (
            alone &&
            ((ends) => {
              run({ alone, ...ends });
            })
          );
        }}
      />{" "}
      拍
    </label>
  );
}
