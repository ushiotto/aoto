//! 画面が、送る依頼に添えること: 何番めに送ったかと、音を出すものか、止めるものか。

use serde::Deserialize;

/// 止めたり、出したりする音。止めることが効くのは、同じものにだけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Sounding {
    /// 曲とクリップ、パッド。
    Song,
    /// 試し聞き。
    Preview,
    /// 聞いている入力。
    Monitor,
}

/// 画面が送った依頼の、送った順。
///
/// 画面は、止める依頼を、答えを待たずに送る。画面の依頼は別々のスレッドで進むので、先に送った起動が、あとから実行されることがある。
/// アプリは、これを見て、もう止めた音を出さない。どの依頼が音を出すか・止めるかは、画面の表 (`src/logic/silencing.ts`) だけが決める。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SendTurn {
    /// 画面の名前。読み込み直すたびに替わり、番号も数え直す。
    pub page: String,
    /// 1 から。送るたびに 1 つ進む。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub number: u64,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub starts: Option<Sounding>,
    /// 曲の停止は、試し聞きも止める。
    #[serde(default)]
    pub stops: Vec<Sounding>,
}
