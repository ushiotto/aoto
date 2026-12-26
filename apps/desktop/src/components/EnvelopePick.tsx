import { laneGroups, laneTitle, type LanePick } from "../logic/lane";
import type { Clip, Track, View } from "../types";

interface Props extends LanePick {
  view: View;
  track: Track;
  clip: Clip;
}

/** エンベロープで動かす先を選ぶ欄。デバイスごとにまとめ、もうエンベロープのある先には印 (●) を付ける。 */
export function EnvelopePick({ view, track, clip, shown, show }: Props) {
  return (
    <select
      className={shown === null ? "lane-pick" : "lane-pick open"}
      aria-label="エンベロープ"
      title="クリップの時間で動かす値を選ぶ (● は、もう線がある)"
      value={shown ?? ""}
      onChange={(e) => {
        show(e.target.value === "" ? null : e.target.value);
      }}
    >
      <option value="">{laneTitle(clip)}</option>
      {laneGroups(view.project, track, clip).map(({ label, options }) => (
        <optgroup key={options[0]?.key} label={label}>
          {options.map((option) => (
            <option key={option.key} value={option.key}>
              {option.drawn ? "● " : ""}
              {label} {option.label}
            </option>
          ))}
        </optgroup>
      ))}
    </select>
  );
}
