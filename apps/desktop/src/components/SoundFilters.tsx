import {
  FILTER_LABELS,
  FILTER_NAMES,
  FILTERS,
  isFiltered,
  isOn,
  UNFILTERED,
  type SoundFilter,
} from "../logic/soundFilter";
import { OpButton } from "./OpButton";

interface Props {
  filter: SoundFilter;
  change: (filter: SoundFilter) => void;
}

/** 見つけた音を絞る欄。いつも出ているので、絞っていることを見落とさない。絞っているあいだだけ、やめるボタンが並ぶ。 */
export function SoundFilters({ filter, change }: Props) {
  return (
    <fieldset className="sound-filters" aria-label="見つけた音を絞る">
      {FILTER_NAMES.map((name) => (
        <select
          key={name}
          className={isOn(filter, name) ? "on" : undefined}
          data-operation="sound_filter"
          aria-label={FILTER_LABELS[name]}
          title={FILTER_LABELS[name]}
          value={filter[name]}
          onChange={(e) => {
            change({ ...filter, [name]: e.target.value });
          }}
        >
          {Object.entries(FILTERS[name]).map(([key, { label }]) => (
            <option key={key} value={key}>
              {label}
            </option>
          ))}
        </select>
      ))}
      {isFiltered(filter) && (
        <OpButton
          operation="sound_filter"
          aria-label="絞るのをやめる"
          title="長さ・レート・チャンネル数で絞るのをやめる"
          onClick={() => {
            change(UNFILTERED);
          }}
        >
          ×
        </OpButton>
      )}
    </fieldset>
  );
}
