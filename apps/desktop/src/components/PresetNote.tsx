import type { PresetNews } from "../hooks/usePresets";

/** 直前の操作でしたことと、知っておくこと。通らなかったなら、その理由。 */
export function PresetNote({ news }: { news: PresetNews | null }) {
  if (news === null) return null;
  const [first, ...rest] = news.texts;
  const lines = (
    <>
      {first}
      {rest.map((text) => (
        <span key={text}>。{text}</span>
      ))}
    </>
  );
  return news.bad ? (
    <p className="error" role="alert">
      {lines}
    </p>
  ) : (
    <output>{lines}</output>
  );
}
