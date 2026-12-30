import type { AssetActions } from "../hooks/useAssets";
import { collecting, fileTitle } from "../logic/assets";
import type { Behind } from "../logic/sessionFiles";
import type { View } from "../types";
import { JobNews } from "./JobNews";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  behind: Behind | null;
  assets: Pick<AssetActions, "tidy" | "closeBehind">;
}

/** 保存や取り戻すが、写せなかった音声ファイルの帯: いくつ、なぜ、どこに残っているかと、集めるボタン。片づけるまで出ている。 */
export function BehindBar({ view, behind, assets }: Props) {
  if (behind === null) return null;
  const { files, from } = behind;
  return (
    <section className="export-news" aria-label="写せなかった音声ファイル">
      <JobNews
        text={`音声ファイル ${files.length} 個を、新しい保存先へ写せなかった。もとのフォルダは、次のところ`}
        notes={[from]}
        warnings={files.map(({ file, reason }) => `${fileTitle(view, file)}: ${reason}`)}
        title={from}
        close={{ operation: "behind_close", label: "写せなかった音声ファイルの知らせを片づける" }}
        putAway={assets.closeBehind}
      >
        <OpButton
          operation="asset_collect"
          title="もとのフォルダから、足りないファイルをもう 1 度写す"
          onClick={() => {
            assets.tidy(view, collecting(from));
          }}
        >
          集める
        </OpButton>
      </JobNews>
    </section>
  );
}
