import { OpButton } from "./OpButton";

interface Props {
  why: string;
  reread: () => void;
  /** 別のフォルダを選ぶところ。 */
  elsewhere: string;
}

/** ライブラリを読めなかった理由と、すること。空のライブラリとは、違う見え方にする。 */
export function LibraryUnread({ why, reread, elsewhere }: Props) {
  return (
    <>
      <p className="error" role="alert">
        ライブラリを読めませんでした。{why}
      </p>
      <p>
        保存したプリセットを消したわけではありません。外付けのディスクなら、つないでから読み直してください。別のフォルダにするなら、
        {elsewhere}で選びます。
      </p>
      <OpButton operation="presets_open" title="ライブラリをもう 1 度読む" onClick={reread}>
        読み直す
      </OpButton>
    </>
  );
}
