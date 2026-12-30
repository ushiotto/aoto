//! ヘルプのうち、表から作るところ。

use crate::Cli;
use aoto_core::{Catalog, ClipParam, MixParam};

/// デバイスのパラメータの表を、ヘルプに載せる文にする。範囲・単位・既定値は `aoto_core` の表
/// ([`aoto_core::ParamId::descriptor`]) から作る (ここに数を書かない)。
pub(crate) fn parameters_help() -> String {
    let rows = Catalog::descriptors().map(|parameter| {
        format!(
            "  {:<16} {:<15} {}. default {}",
            parameter.id.name(),
            home_of(&parameter),
            parameter.allowed(),
            parameter.default,
        )
    });
    let header = format!(
        "PARAM (name, what has it, VALUE. pad: a pad of the instrument drums, written pad:<PAD> as the device):\n  {:<16} {:<15} VALUE",
        "PARAM", "DEVICE"
    );
    std::iter::once(header)
        .chain(rows)
        .collect::<Vec<_>>()
        .join("\n")
}

/// パラメータを持つもの: デバイスの種類と、ドラムのパッド。
pub(crate) fn home_of(parameter: &aoto_core::ParamDescriptor) -> String {
    let device = parameter.device.name();
    match parameter.pads {
        aoto_core::PadUse::Never => device.to_owned(),
        aoto_core::PadUse::Both => format!("{device}, pad"),
        aoto_core::PadUse::Only => "pad".to_owned(),
    }
}

/// ストリップとマスターの値の表を、ヘルプに載せる文にする ([`aoto_core::MixParam::descriptor`] から作る)。
pub(crate) fn mix_parameters_help() -> String {
    let rows = MixParam::ALL.map(|param| {
        let row = param.descriptor();
        format!(
            "  {:<14} {}. default {}",
            param.name(),
            row.allowed(),
            row.default
        )
    });
    format!("PARAM:\n{}", rows.join("\n"))
}

/// オーディオクリップの値の表を、ヘルプに載せる文にする ([`aoto_core::ClipParam::descriptor`] から作る)。
pub(crate) fn clip_parameters_help() -> String {
    let rows = ClipParam::ALL.map(|param| {
        let row = param.descriptor();
        format!(
            "  {:<14} {}. default {}",
            param.name(),
            row.allowed(),
            row.default
        )
    });
    format!("PARAM:\n{}", rows.join("\n"))
}

/// `aoto` のコマンドの定義。値を設定するコマンドのヘルプに、値の表を足したもの。
pub(crate) fn command() -> clap::Command {
    <Cli as clap::CommandFactory>::command()
        .mut_subcommand("device-set-param", |sub| sub.after_help(parameters_help()))
        .mut_subcommand("track-set-mix", |sub| sub.after_help(mix_parameters_help()))
        .mut_subcommand("clip-set-sound", |sub| {
            sub.after_help(clip_parameters_help())
        })
}
