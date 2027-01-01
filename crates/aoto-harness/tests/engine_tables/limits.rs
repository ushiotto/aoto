//! 画面が、断られた理由の文に入れる上限。コマンドの検査が見るのと同じ定数から作る。

use aoto_core::{
    LFO_BEATS, LFO_HZ, MAX_ASSETS, MAX_ASSET_BYTES, MAX_ASSET_CHANNELS, MAX_ASSET_NAME_BYTES,
    MAX_BPM, MAX_CHAIN_NAME_BYTES, MAX_COUNT_IN_BARS, MAX_ENVELOPES_PER_CLIP, MAX_ENVELOPE_POINTS,
    MAX_FOLLOW_CHANCE, MAX_FOLLOW_COUNT, MAX_GROUP_DEPTH, MAX_HISTORY_DEVICES, MAX_KEYED_DEVICES,
    MAX_LFOS_PER_TRACK, MAX_LFO_TARGETS, MAX_MACRO_NAME_BYTES, MAX_MAPPED_CC, MAX_MAPPINGS,
    MAX_METRONOME_DB, MAX_NAME_BYTES, MAX_NOTES_PER_CLIP, MAX_OFFSET_BEATS, MAX_PAD_NAME_BYTES,
    MAX_PARTS, MAX_PLACEMENTS, MAX_RETURNS, MAX_SAMPLE_RATE_HZ, MAX_SIGNATURE_CHANGES,
    MAX_TEMPO_CHANGES, MAX_TIME_SIGNATURE_DENOMINATOR, MAX_TIME_SIGNATURE_NUMERATOR, MAX_TRACKS,
    MAX_WARP_BEATS, MAX_WARP_MARKERS, MIN_BPM, MIN_LOOP_BEATS, MIN_METRONOME_DB,
    MIN_SAMPLE_RATE_HZ, MIN_TEMPO_STRETCH,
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
        "tracks": MAX_TRACKS,
        "tempo": [MIN_BPM, MAX_BPM],
        "signature": [MAX_TIME_SIGNATURE_NUMERATOR, MAX_TIME_SIGNATURE_DENOMINATOR],
        "clip_notes": MAX_NOTES_PER_CLIP,
        "name_bytes": MAX_NAME_BYTES,
        "assets": MAX_ASSETS,
        "asset_bytes": MAX_ASSET_BYTES,
        "asset_channels": MAX_ASSET_CHANNELS,
        "asset_rate": [MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ],
        "asset_name_bytes": MAX_ASSET_NAME_BYTES,
        "follow_count": MAX_FOLLOW_COUNT,
        "follow_chance": MAX_FOLLOW_CHANCE,
        "mapped_cc": MAX_MAPPED_CC,
        "mappings": MAX_MAPPINGS,
        "offset_beats": MAX_OFFSET_BEATS,
        "placements": MAX_PLACEMENTS,
        "signature_changes": MAX_SIGNATURE_CHANGES,
        "tempo_changes": MAX_TEMPO_CHANGES,
        "tempo_stretch_beats": MIN_TEMPO_STRETCH.to_f64(),
        "loop_beats": MIN_LOOP_BEATS,
        "metronome_db": [MIN_METRONOME_DB, MAX_METRONOME_DB],
        "count_in_bars": MAX_COUNT_IN_BARS,
    });
    format!(
        "{header}\n/** 断られた理由の文に入れる上限: ノートと点とマーカーの合計 (プロジェクト全体)、点 (エンベロープ 1 つ)、エンベロープ (クリップ 1 つ)、LFO (トラック 1 本) とその先、LFO の速さ (拍と Hz)、マーカーとその拍、グループの重なり、リターン、鍵を持つデバイス、ディレイの類、名前のバイト数。範囲のあるものは [最小, 最大] (拍子は、分子と分母の最大)。Rust の `MAX_PARTS` などの写し。 */\nexport const LIMITS = {limits} as const;\n"
    )
}
