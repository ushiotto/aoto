import { LIMITS } from "../../parameters";
import type { RoutingError } from "../../types";
import { KIND_NAMES } from "../devices";
import type { Names } from "./names";
import { rackText } from "./rack";
import { mixText } from "./values";

/** 出力・センド・鍵が断られた理由。 */
export function routingText(why: RoutingError, names: Names): string {
  switch (why.name) {
    case "not_a_group":
      return `${names.trackId(why.of)}はグループではありません。トラックの出力先は、マスターかグループです`;
    case "not_a_return":
      return `${names.trackId(why.of)}はリターンではありません。センドの先は、リターンです`;
    case "return_into_group":
      return "リターンの出力先は、いつもマスターです。グループには入れられません";
    case "loop":
      return `${names.trackId(why.of)}の音が、自分に戻ってきます。出力・センド・コンプレッサーの鍵は、輪にできません`;
    case "too_deep":
      return `グループの重なりは ${LIMITS.group_depth} 段までです`;
    case "too_many_returns":
      return `リターンは ${LIMITS.returns} 本までです`;
    case "unordered":
      return `${names.trackId(why.of)}のセンドの並び順が違います`;
    case "no_such_send":
      return `${names.trackId(why.of.from)}から${names.trackId(why.of.to)}へのセンドはありません。先に、センドを足してください`;
    case "no_key":
      return `${KIND_NAMES[why.of]} に、鍵はありません。ほかのトラックを聞けるのは、コンプレッサーだけです`;
    case "no_such_key":
      return "コンプレッサーの鍵にしたトラックは、もうありません";
    case "too_many_keys":
      return `ほかのトラックを鍵にできるコンプレッサーは ${LIMITS.keyed} 個までです。どれか 1 つの鍵を外してください`;
    case "level":
      return mixText("センドの量", why.of.param, why.of.found);
    case "rack":
      return rackText(why.of, names);
    default:
      return why satisfies never;
  }
}
