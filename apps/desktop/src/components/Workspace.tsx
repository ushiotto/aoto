import { Keys } from "../hooks/useKeys";
import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { Front } from "./Front";
import { Overlays } from "./Overlays";

interface Props {
  view: View;
  session: Session;
}

/**
 * 1 つの文書の画面: 上の帯、トランスポートの帯、トラックとシーンのマス目、ピアノロール (その右に、開いていればデバイスチェーンか、音を探す欄)、モニターの帯 (入力を聞くトラックがあるとき)、録音の帯 (録っているか、結果があるとき)、演奏の結果の帯、下の帯。その上に重ねて、ダイアログ
 * (窓を閉じる確認、保存の競合、前の起動が残した作業、ショートカットの一覧、音声ファイルの一覧、テイクの一覧、音の書き出し)。ダイアログが出ているあいだ、うしろの画面は操作できない (`inert`)。
 */
export function Workspace({ view, session }: Props) {
  return (
    <Keys value={session.keys.operations}>
      <Front view={view} session={session} />
      <Overlays session={session} />
    </Keys>
  );
}
