import { useMore } from "../hooks/useMore";
import type { Feed } from "../logic/routing";
import { ROLE_NAMES } from "../logic/slots";
import type { Track } from "../types";

interface Props {
  /** リターンかグループ。 */
  bus: Track;
  feeds: readonly Feed[];
}

/** クリップのスロットの代わりに、リターンとグループの列に出すもの: 役割の名前と、ここへ来る音の一覧。 */
export function Feeds({ bus, feeds }: Props) {
  const what = bus.role === "group" ? "中身" : "送り元";
  const more = useMore<HTMLUListElement>(feeds.length);
  return (
    <div
      className="feeds"
      title={feeds.length === 0 ? `${what}はまだない。トラックの行き先 (I/O) でつなぐ` : undefined}
    >
      <div className="feeds-view">
        <div className="feeds-head">
          <strong>{ROLE_NAMES[bus.role]}</strong>
          <span className="dim">
            {bus.role === "group" ? "内" : "元"} {feeds.length}
          </span>
        </div>
        <ul {...more} aria-label={`${bus.name} の${what}`}>
          {feeds.map(({ id, text, depth }) => (
            <li key={id} className="fit" title={text} style={{ paddingLeft: `${depth * 10}px` }}>
              {text}
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
