import type { Route } from "../logic/routing";
import { OpButton } from "./OpButton";

interface Props {
  /** トラックの名前。 */
  name: string;
  route: Route;
  /** 行き先の欄が開いているか。 */
  open: boolean;
  toggle: () => void;
}

/**
 * 見出しの下の 1 行: 音がどこへ行くか。左の縦線の数が、入っているグループの段の数。押すと、行き先の欄が開く。
 */
export function RouteRow({ name, route, open, toggle }: Props) {
  const { depth, output, path, sends } = route;
  const inside = depth === 0 ? "" : ` (グループ ${depth} 段の中)`;
  return (
    <div className="route">
      <OpButton
        operation="routing_open"
        className="route-open"
        aria-label={`${name} の行き先: ${path}、センド ${sends}`}
        aria-pressed={open}
        title={`→ ${path}${inside}、センド ${sends} — クリックで行き先の欄を${open ? "閉じる" : "開く"}`}
        onClick={toggle}
      >
        {depth > 0 && <span className="route-depth" style={{ width: `${depth * 4}px` }} aria-hidden="true" />}
        <span className="fit">→ {output}</span>
        {sends > 0 && <span className="route-sends">S{sends}</span>}
      </OpButton>
    </div>
  );
}
