import { EVERY_KEY, isKeyKind, KEY_KINDS, type KeyFind } from "../logic/keyFind";
import { SearchInput } from "./TextFields";

interface Props {
  find: KeyFind;
  change: (find: KeyFind) => void;
  /** 当たった行の数。 */
  count: number;
}

/** ショートカットの一覧から、行を探す欄。 */
export function KeyFinder({ find, change, count }: Props) {
  return (
    <div className="key-steps key-finder">
      <SearchInput
        focused={false}
        label="操作を、名前・キー・CLI で探す"
        value={find.words}
        onChange={(words) => {
          change({ ...find, words });
        }}
      />
      <select
        className="key-kind"
        data-operation="key_find"
        aria-label="キーの付き方で絞る"
        value={find.kind}
        onChange={({ target: { value } }) => {
          change({ ...find, kind: isKeyKind(value) ? value : EVERY_KEY.kind });
        }}
      >
        {Object.entries(KEY_KINDS).map(([kind, label]) => (
          <option key={kind} value={kind}>
            {label}
          </option>
        ))}
      </select>
      <output className="dim">{count} 件</output>
    </div>
  );
}
