import type { KeyDesk } from "../hooks/useKeyDesk";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { isChanged, keysText } from "../logic/keyChange";
import type { KeyRow } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  desk: KeyDesk;
}

/** 断りと、そこから 1 押しでできること。 */
function Refused({ desk: { refused, ask } }: Props) {
  if (refused === null) return null;
  const { text, way } = refused;
  return (
    <p className="key-refused" role="alert">
      <span className="error">{text}</span>
      {way !== null && (
        <OpButton
          operation="key_take"
          onClick={() => {
            ask(way.request);
          }}
        >
          {way.label}
        </OpButton>
      )}
    </p>
  );
}

/** 1 つの操作のキーを替える欄。「押すところ」にフォーカスがあるあいだ、押したキーは、どの操作にも届かず、ここへ来る。 */
export function KeyPanel({ desk, row }: Props & { row: KeyRow }) {
  const box = useFocusOnMount<HTMLElement>();
  const target = useKeyTarget({ cancel: desk.close });
  const typing = useKeyTarget({ typed: desk.typed });
  const adds = desk.editing?.adds === true;
  return (
    <section className="key-panel" aria-label="キーを替える" {...target}>
      <div className="key-steps">
        <strong>{row.label}</strong>
        <span>いま {keysText(row.keys)}</span>
        {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- 押したキーそのものを受け取るので、Enter や Space で押すボタンにはできない */}
        <section ref={box} className="key-press" aria-label="新しいキー" tabIndex={0} {...typing}>
          {adds ? "足すキーを押してください" : "新しいキーを押してください"}
        </section>
        <OpButton
          operation="key_change"
          aria-pressed={adds}
          className={adds ? "on" : undefined}
          title="いまのキーを残して、もう 1 つ付ける"
          onClick={desk.toggleAdds}
        >
          足す
        </OpButton>
        <OpButton operation="key_change" disabled={row.keys.length === 0} onClick={desk.clear}>
          キーなしにする
        </OpButton>
        <OpButton operation="key_reset" disabled={!isChanged(row)} onClick={desk.reset}>
          既定 ({keysText(row.default)}) に戻す
        </OpButton>
        <OpButton operation="cancel" title="替えずに閉じる (Esc)" onClick={desk.close}>
          やめる
        </OpButton>
      </div>
      <Refused desk={desk} />
    </section>
  );
}

/** すべてを既定に戻す前の確認。取り消せないので、尋ねる。 */
export function KeyResetAll({ desk }: Props) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel: desk.close });
  return (
    <section className="key-panel" aria-label="すべてを既定に戻す" {...target}>
      <div className="key-steps">
        <span>自分で替えたキーを、すべて既定に戻しますか? Undo では戻りません。</span>
        <OpButton operation="key_reset" onClick={desk.reset}>
          すべて戻す
        </OpButton>
        <OpButton operation="cancel" ref={no} title="戻さない (Esc)" onClick={desk.close}>
          やめる
        </OpButton>
      </div>
      <Refused desk={desk} />
    </section>
  );
}
