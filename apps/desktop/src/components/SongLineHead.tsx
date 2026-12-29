import { hostIdFrom, lineHostsOf } from "../logic/lineHost";
import type { LineChange, LineView } from "../logic/songLine";
import type { Project } from "../types";

interface Props {
  project: Project;
  shown: LineView;
  showLine: (change: LineChange) => void;
}

/** 線の欄の見出し: どのトラックの、どの値の線か。行の無いリターン・グループ・マスターの線も、ここから開く。 */
export function SongLineHead({ project, shown: { track, groups, value }, showLine }: Props) {
  return (
    <div className="song-line-picks">
      <select
        aria-label="線のトラック"
        title="線を見せるトラック。配置を選ぶと、そのトラックに替わる"
        value={track.id}
        onChange={(e) => {
          showLine({ track: hostIdFrom(e.target.value) });
        }}
      >
        {lineHostsOf(project).map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </select>
      <select
        aria-label="線の値"
        title="曲の時間で動かす値を選ぶ (● は、もう線がある)"
        value={value.key}
        onChange={(e) => {
          showLine({ track: track.id, value: e.target.value });
        }}
      >
        {groups.map(({ label, options }) => (
          <optgroup key={options[0]?.key} label={label}>
            {options.map((option) => (
              <option key={option.key} value={option.key}>
                {option.drawn ? "● " : ""}
                {label === track.name ? option.label : `${label} ${option.label}`}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
    </div>
  );
}
