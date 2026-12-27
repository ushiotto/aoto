import { fileName } from "../logic/cli";
import { plain } from "../logic/plainText";
import { folderText, guideText, missingTexts, needsScan } from "../logic/sounds";
import { useMore } from "../hooks/useMore";
import type { SoundActions } from "../hooks/useSounds";
import type { Job, JobId } from "../types";
import { CutText } from "./CutText";
import { JobProgress } from "./JobProgress";
import { OpButton } from "./OpButton";

interface Props {
  sounds: SoundActions;
  /** 進んでいる、フォルダを見る仕事 (画面が頼んだものとは限らない)。 */
  scan: Job | null;
  cancel: (job: JobId) => void;
  /** フォルダを足して、できたら、フォーカスを「いま調べる」へ移す。 */
  add: () => void;
}

/** 見るフォルダと、足す・外す・調べるボタン。フォルダを足しても、調べるのは、ボタンを押したとき。 */
export function SoundFolders({ sounds, scan, cancel, add }: Props) {
  const { report } = sounds.list;
  const more = useMore<HTMLUListElement>(report?.folders.length ?? 0);
  if (report === null) return null;
  const busy = scan !== null || sounds.acting;
  const guide = guideText(report, scan !== null);
  const { folders } = report;
  return (
    <div className="sound-folders">
      {folders.length > 0 && (
        <ul {...more} aria-label="音を探すフォルダ">
          {folders.map((folder) => {
            const text = folderText(folder);
            const name = plain(fileName(folder.path));
            return (
              <li
                key={folder.path}
                title={[folder.path, text, folder.problem ?? ""]
                  .map((part) => plain(part))
                  .join("\n")
                  .trimEnd()}
              >
                <CutText text={name} tail={8} />
                <span className={`fit ${folder.state === "missing" ? "error" : "dim"}`}>{text}</span>
                <OpButton
                  operation="sound_folder_remove"
                  className="sound-drop"
                  aria-label={`${name} を、探すフォルダから外す`}
                  title="探すフォルダから外す (中のファイルには触らない)"
                  onClick={() => {
                    sounds.remove(folder.path);
                  }}
                >
                  ×
                </OpButton>
              </li>
            );
          })}
        </ul>
      )}
      {missingTexts(folders).map((text) => (
        <p key={text} className="error">
          {text}
        </p>
      ))}
      {guide !== null && <p>{guide}</p>}
      <div className="preset-bar">
        <OpButton
          operation="sound_folder_add"
          title={busy ? "いまの確認が終わってから" : "音を探すフォルダを足す (中身は読むだけ)"}
          disabled={busy}
          onClick={add}
        >
          フォルダを足す…
        </OpButton>
        {folders.length > 0 && (
          <OpButton
            operation="sound_scan"
            title={busy ? "いまの確認が終わってから" : "フォルダを調べて、音の一覧を新しくする"}
            disabled={busy}
            onClick={sounds.scan}
          >
            {needsScan(report) ? "いま調べる" : "調べ直す"}
          </OpButton>
        )}
      </div>
      <JobProgress job={scan} cancel={cancel} />
      {sounds.problem !== null && (
        <p className="error" role="alert">
          {sounds.problem}
        </p>
      )}
    </div>
  );
}
