//! 画面が、断られた理由の文に入れる上限。コマンドの検査が見るのと同じ定数から作る。

use aoto_core::{
    LFO_BEATS, LFO_HZ, MAX_CHAIN_NAME_BYTES, MAX_ENVELOPES_PER_CLIP, MAX_ENVELOPE_POINTS,
    MAX_GROUP_DEPTH, MAX_HISTORY_DEVICES, MAX_KEYED_DEVICES, MAX_LFOS_PER_TRACK, MAX_LFO_TARGETS,
    MAX_MACRO_NAME_BYTES, MAX_PAD_NAME_BYTES, MAX_PARTS, MAX_RETURNS, MAX_WARP_BEATS,
    MAX_WARP_MARKERS,
};
use serde_json::json;

pub fn limits(header: &str) -> String {
    let limits = json!({
        "parts": MAX_PARTS,
        "points": MAX_ENVELOPE_POINTS,
        "envelopes": MAX_ENVELOPES_PER_CLIP,
        "lfos": MAX_LFOS_PER_TRACK,
        "lfo_targets": MAX_LFO_TARGETS,
        "lfo_beats": [LFO_BEATS.start(), LFO_BEATS.end()],
        "lfo_hz": [LFO_HZ.start(), LFO_HZ.end()],
        "markers": MAX_WARP_MARKERS,
        "warp_beats": MAX_WARP_BEATS,
        "group_depth": MAX_GROUP_DEPTH,
        "returns": MAX_RETURNS,
        "keyed": MAX_KEYED_DEVICES,
        "histories": MAX_HISTORY_DEVICES,
        "pad_name_bytes": MAX_PAD_NAME_BYTES,
        "chain_name_bytes": MAX_CHAIN_NAME_BYTES,
        "macro_name_bytes": MAX_MACRO_NAME_BYTES,
    });
    format!(
        "{header}\n/** 断られた理由の文に入れる上限: ノートと点とマーカーの合計 (プロジェクト全体)、点 (エンベロープ 1 つ)、エンベロープ (クリップ 1 つ)、LFO (トラック 1 本) とその先、LFO の速さ (拍と Hz)、マーカーとその拍、グループの重なり、リターン、鍵を持つデバイス、ディレイの類、名前のバイト数。Rust の `MAX_PARTS` などの写し。 */\nexport const LIMITS = {limits} as const;\n"
    )
}
