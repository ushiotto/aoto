/** 数と大きさの 1 行。開くと、ファイルの名前が並ぶ。 */
export function FileNames({ summary, files }: { summary: string; files: readonly string[] }) {
  return (
    <details className="file-names">
      <summary>{summary}</summary>
      <ul>
        {files.map((file) => (
          <li key={file} className="fit" title={file}>
            {file}
          </li>
        ))}
      </ul>
    </details>
  );
}
