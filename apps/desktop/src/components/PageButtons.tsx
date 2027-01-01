import { useKeyNames } from "../hooks/useKeys";
import { OpButton } from "./OpButton";

interface Props {
  /** 曲の画面を開いているか。 */
  song: boolean;
  show: (song: boolean) => void;
}

/** セッションの画面と曲の画面を切り替えるボタン。どちらが開いているかは、`aria-pressed` でも言う。 */
export function PageButtons({ song, show }: Props) {
  const { tooltipOf } = useKeyNames();
  return (
    <span className="pages">
      <OpButton
        operation="page_session"
        className="page"
        aria-pressed={!song}
        title={tooltipOf("page_session")}
        onClick={() => {
          show(false);
        }}
      >
        Session
      </OpButton>
      <OpButton
        operation="page_song"
        className="page"
        aria-pressed={song}
        title={tooltipOf("page_song")}
        onClick={() => {
          show(true);
        }}
      >
        Song
      </OpButton>
    </span>
  );
}
