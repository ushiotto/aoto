import { cutMiddle } from "../logic/cutText";

interface Props {
  className?: string;
  text: string;
  /** 入りきらないときも、いつも見せる、うしろの字の数。 */
  tail: number;
}

/** 入りきらなければ真ん中を省く、1 行の文字。 */
export function CutText({ className = "", text, tail }: Props) {
  const [head, end] = cutMiddle(text, tail);
  return (
    <span className={`cut ${className}`}>
      <span className="fit">{head}</span>
      {end !== "" && <span>{end}</span>}
    </span>
  );
}
