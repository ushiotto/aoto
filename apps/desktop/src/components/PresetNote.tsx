import type { PresetActions } from "../hooks/usePresets";
import { waitingText, type NewsPlace } from "../logic/presetNews";

interface Props {
  presets: PresetActions;
  /** この欄。ほかの欄で押したものの結果は、出さない。 */
  at: NewsPlace;
}

/** この欄でした操作の結果と、知っておくこと。通らなかったなら、その理由。続けて押したものは、待っている数も。 */
export function PresetNote({ presets: { news, waiting }, at }: Props) {
  const results = news.get(at) ?? [];
  const loading = waitingText(waiting, at);
  const done = results.filter(({ bad }) => !bad);
  if (results.length === 0 && loading === null) return null;
  return (
    <div className="preset-note">
      {results
        .filter(({ bad }) => bad)
        .map(({ id, texts }) => (
          <p key={id} className="error" role="alert">
            {texts.join("。")}
          </p>
        ))}
      {(done.length > 0 || loading !== null) && (
        <output>
          {done.map(({ id, texts }) => (
            <span key={id}>{texts.join("。")}</span>
          ))}
          {loading !== null && <span>{loading}</span>}
        </output>
      )}
    </div>
  );
}
