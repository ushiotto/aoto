import type { BounceActions } from "../hooks/useBounce";
import { bounceNews, isLatest, placeOf } from "../logic/bounceReport";
import type { View } from "../types";
import { JobNews } from "./JobNews";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  bounces: Pick<BounceActions, "end" | "show" | "putAway">;
}

/** バウンスの帯: 終わったら、片づけるまで、その結果と、できたものを見せるボタン。進み具合は、下の帯に出る。 */
export function BounceBar({ view, bounces: { end, show, putAway } }: Props) {
  if (end === null || end.document !== view.document) return null;
  const news = bounceNews(end, isLatest(end, view));
  return (
    <section className="export-news" aria-label="トラックのバウンス">
      <JobNews
        {...news}
        title={news.text}
        close={{ operation: "bounce_news_close", label: "バウンスの結果を片づける" }}
        putAway={putAway}
      >
        {placeOf(end, view) !== null && (
          <OpButton
            operation="bounce_show"
            title="できたクリップか配置を選んで、見えるところに出す"
            onClick={() => {
              show(view);
            }}
          >
            見る
          </OpButton>
        )}
      </JobNews>
    </section>
  );
}
