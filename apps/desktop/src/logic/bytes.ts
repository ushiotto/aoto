// ファイルの大きさの書き方。
const UNITS = ["KiB", "MiB", "GiB"] as const;

/** 大きさを、読める単位で (`812 B`、`12.3 KiB`)。 */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const power = Math.min(Math.floor(Math.log2(bytes) / 10), UNITS.length);
  return `${(bytes / 1024 ** power).toFixed(1)} ${UNITS[power - 1] ?? ""}`;
}
