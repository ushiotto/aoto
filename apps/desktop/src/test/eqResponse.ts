// エンジンが作った、EQ の周波数特性の答えの表。画面の式の答え合わせだけに使い、アプリには入れない。
import { EQ_RESPONSE } from "../bindings/EQ_RESPONSE";

export { EQ_RESPONSE } from "../bindings/EQ_RESPONSE";

/** 名前が `name` の設定。 */
export function settingsOf(name: string) {
  const found = EQ_RESPONSE.find((row) => row.name === name);
  if (found === undefined) throw new Error(`no case ${name}`);
  return found.settings;
}
