// ショートカットの一覧で、キーを替える操作 (src/logic/keymap.ts の表の一部)。キーはない: 一覧は、キーを替えても必ず開けるように、ボタンでも開く。
import type { Operation } from "./keyPress";
import { request, screenOnly } from "./keyRow";

export const KEY_CHANGES = [
  request(
    "key_change",
    "操作のキーを替える・足す・なくす (ショートカットの一覧で、キーを押す)",
    ["keys_set"],
    "aoto --live keys-set <操作> <キー> / aoto --live keys-clear <操作>",
  ),
  request(
    "key_take",
    "ほかの操作が使っているキーを、そこから外して付ける",
    ["keys_set", "keys_reset"],
    "aoto --live keys-set <操作> <キー> --take / aoto --live keys-reset <操作> --take",
  ),
  screenOnly(
    "key_find",
    "ショートカットの一覧を、言葉とキーの付き方で絞る",
    "一覧に出す行を選ぶだけで、キーの割り当ては変えない",
    "一覧を開き、Tab で欄へ移って打つ",
  ),
  request("key_reset", "操作のキーを既定に戻す・すべてを戻す", ["keys_reset"], "aoto --live keys-reset [<操作>]"),
] as const satisfies readonly Operation[];
