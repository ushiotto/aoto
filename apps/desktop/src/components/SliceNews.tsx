import type { SliceActions } from "../hooks/useSlices";
import type { Action } from "../logic/action";
import { muteOriginal } from "../logic/sliceRequests";
import { doubledBy, isThere, sliceNews } from "../logic/sliceWords";
import type { View } from "../types";
import { JobNews } from "./JobNews";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  slices: Pick<SliceActions, "end" | "putAway">;
  run: (action: Action) => void;
}

/** 切り分けたあとの帯: 何ができたかと、もとのクリップが一緒に鳴るなら、もとのトラックをミュートするボタン。ひとりでには、しない。 */
export function SliceNews({ view, slices: { end, putAway }, run }: Props) {
  if (end === null || !isThere(end, view)) return null;
  const news = sliceNews(end, view);
  const doubled = doubledBy(end, view);
  return (
    <section className="export-news" aria-label="クリップの切り分け">
      <JobNews
        {...news}
        title={news.text}
        close={{ operation: "slice_news_close", label: "切り分けの結果を片づける" }}
        putAway={putAway}
      >
        {doubled !== null && (
          <OpButton
            operation="slice_mute"
            title={`もとのトラック (${doubled.name}) をミュートする。Undo は、切り分けとは別の 1 回`}
            onClick={() => {
              run(muteOriginal(doubled));
            }}
          >
            もとをミュート
          </OpButton>
        )}
      </JobNews>
    </section>
  );
}
