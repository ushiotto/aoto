import type { FoundList } from "../hooks/useFoundList";
import type { SoundActions } from "../hooks/useSounds";
import { SoundFilters } from "./SoundFilters";
import { SearchInput } from "./TextFields";

interface Props {
  sounds: Pick<SoundActions, "list" | "search" | "filter">;
  field: FoundList["field"];
}

/** 探す言葉と、絞る一覧。低い窓では 1 行に並べる (src/styles/library.css): 見つけた音の行を、押し出さない。 */
export function SoundSearch({ sounds: { list, search, filter }, field }: Props) {
  return (
    <div className="sound-search">
      <div className="found-search" {...field}>
        <SearchInput focused label="音を名前とフォルダで探す" value={list.words} onChange={search} />
      </div>
      <SoundFilters filter={list.filter} change={filter} />
    </div>
  );
}
