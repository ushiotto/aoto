//! いちばん新しい編集が、頼まれたことのほかに起こしたこと: 外れたもの、置いてきたもの、もとに残ったもの。
//!
//! どれも、編集が通ったことに変わりはなく、Undo で戻る。ただ、頼んだ人の目の前では起きないので、答えで言う。
//!
//! 種類を足すには、[`Aftermath`] に項目を 1 つ足し、[`Aftermath::note`] か [`Aftermath::note_after`] で集める。答え・画面・CLI は、この値を
//! まるごと運ぶので、ほかに足すところはない。画面の言葉 (`logic/aftermath.ts`) は、足すまで型が通らない。

use serde::{Deserialize, Serialize};

use crate::chain_copy::StayedTargets;
use crate::change::Change;
use crate::command::Command;
use crate::envelope::DroppedEnvelope;
use crate::exits::{ChainHearing, Exits};
use crate::macros::{self, DroppedMacroTarget};
use crate::mapping::DroppedMapping;
use crate::pads::PadCount;
use crate::project::Project;
use crate::signatures::ShortBar;
use crate::time_edit::RemovedTime;

/// 文書のいちばん新しい編集が、頼まれたことのほかに起こしたこと。次の編集 (Undo を含む) で、すべて空になる。空の項目は、JSON に出ない。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct Aftermath {
    /// クリップを別のトラックへ移した・写した編集が、置いてきたエンベロープ (先が、そのトラックにない)。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<DroppedEnvelope>>", optional))]
    pub dropped_envelopes: Vec<DroppedEnvelope>,
    /// デバイスがラックからいなくなった編集 (抜く・外へ出す) で、マクロが失った先。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<DroppedMacroTarget>>", optional))]
    pub dropped_macro_targets: Vec<DroppedMacroTarget>,
    /// 先 (トラック・デバイス・センド・マクロ・シーン) と一緒に消えた、MIDI の割り当て。`mapping-remove` で自分から消したものは、入らない。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<DroppedMapping>>", optional))]
    pub dropped_mappings: Vec<DroppedMapping>,
    /// ラックのチェーンを複製した編集で、もとのチェーンに残ったものの数 (エンベロープ・LFO の先・MIDI の割り当て)。複製 1 本に 1 つ。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<StayedTargets>>", optional))]
    pub stayed_targets: Vec<StayedTargets>,
    /// 別の音源を選んでいて見えなかったのに、消えたドラムのパッドの数。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PadCount>>", optional))]
    pub dropped_pads: Vec<PadCount>,
    /// パッドを足して音源をドラムにしたら、前に作ったパッドも戻ったトラックの、いまの数 (足した 1 枚も入れて)。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PadCount>>", optional))]
    pub returned_pads: Vec<PadCount>,
    /// 名指ししていたチェーンがなくなって、名指しなしに戻ったパッドの数。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PadCount>>", optional))]
    pub unchained_pads: Vec<PadCount>,
    /// 前からあるチェーンのうち、聞くパッドの変わったもの: 名指ししたパッドだけを聞くようになったか、名指しのないパッドをすべて聞くようになった。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ChainHearing>>", optional))]
    pub chain_hearing: Vec<ChainHearing>,
    /// 拍子の変化がその途中に来て、短く終わるようになった小節。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ShortBar>>", optional))]
    pub short_bars: Vec<ShortBar>,
    /// 曲の時間を抜いた (入れた) 編集で、曲から消えた配置と線の点と拍子の変化の数。編集 1 つに 1 つ。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<RemovedTime>>", optional))]
    pub removed_time: Vec<RemovedTime>,
}

impl Aftermath {
    /// これから `command` の変更 `planned` を当てる。`project` は、当てる前の姿: 消えるものの名前は、ここでしか分からない。
    pub(crate) fn note(&mut self, project: &Project, command: &Command, planned: &[Change]) {
        self.dropped_envelopes
            .extend(project.envelopes_left_by(command));
        self.dropped_macro_targets.extend(macros::dropped(planned));
        self.dropped_mappings
            .extend(project.mappings_lost_by(command, planned));
        self.dropped_pads.extend(project.hidden_pads_lost(command));
        self.returned_pads.extend(project.pads_returning(command));
        self.short_bars
            .extend(project.bars_cut_by(command, planned));
        self.removed_time
            .extend(project.lost_with_time(command, planned));
    }

    /// `command` を当てた。`project` は、当てたあとの姿。
    pub(crate) fn note_after(&mut self, project: &Project, command: &Command) {
        self.stayed_targets.extend(project.stayed(command));
    }

    /// まとまりをすべて当てた。`before` は、はじめの姿。
    pub(crate) fn note_whole(&mut self, before: &Exits, project: &Project) {
        (self.unchained_pads, self.chain_hearing) = before.changed(project);
    }
}
