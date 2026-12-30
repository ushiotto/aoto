import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { amountText, KEPT_DAYS } from "../logic/housekeeping";
import type { AssetFile } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  /** いっしょに消える、期限の来たもの。 */
  due: readonly AssetFile[];
  confirm: () => void;
  cancel: () => void;
}

/** 隔離の前の確認。期限の来たものが、いっしょに消える (戻せない) ときだけ出る。フォーカスは「やめる」に置く。 */
export function PurgeConfirm({ due, confirm, cancel }: Props) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel });
  return (
    <div className="tidy-row" role="alertdialog" aria-label="隔離してよいか" {...target}>
      <span className="error">
        隔離してから {KEPT_DAYS} 日たった {amountText(due)} は、いっしょに消える。これは戻せない
      </span>
      <OpButton operation="asset_purge" title="隔離し、期限の来たものを消す (戻せない)" onClick={confirm}>
        隔離して、消す
      </OpButton>
      <OpButton operation="cancel" ref={no} title="何もしない (Esc)" onClick={cancel}>
        やめる
      </OpButton>
    </div>
  );
}
