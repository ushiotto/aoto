import { hostIdFrom, lineHostsOf } from "../logic/lineHost";
import type { LineDesk } from "../hooks/useSongLine";
import type { LineView } from "../logic/songLine";
import { OpButton } from "./OpButton";

interface Props extends Pick<LineDesk, "view" | "showLine" | "host" | "showChain"> {
  shown: LineView;
}

/**
 * 線の欄の見出し: どのトラックの、どの値の線か。行の無いリターン・グループ・マスターの線も、ここから開く。トラックの一覧の横の
 * FX は、そのトラックかマスターの欄 (デバイスチェーンか行き先) を、右に開く: 行の無いものの欄へは、曲の画面では、ここから。
 */
export function SongLineHead({ view, shown: { track, groups, value }, showLine, host, showChain }: Props) {
  const isOpen = host === track.id;
  return (
    <div className="song-line-picks">
      <div className="song-line-host">
        <select
          aria-label="線のトラック"
          title="線を見せるトラック。配置を選ぶと、そのトラックに替わる"
          value={track.id}
          onChange={(e) => {
            showLine({ track: hostIdFrom(e.target.value) });
          }}
        >
          {lineHostsOf(view.project).map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
        <OpButton
          operation="chain_open"
          className="song-line-open"
          aria-label="線のトラックの欄"
          aria-pressed={isOpen}
          title={`${track.name} の欄 (${track.id === "master" ? "デバイスチェーン" : "デバイスチェーンと行き先"}) を${isOpen ? "閉じる" : "開く"}`}
          onClick={() => {
            showChain(isOpen ? null : track.id);
          }}
        >
          FX
        </OpButton>
      </div>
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
