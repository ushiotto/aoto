//! プリセット (`.aotopreset`) の中身の形: デバイス 1 つか、チェーン 1 本か、ラック 1 つの設定。ここは文字列だけを扱い、ファイルには触れない
//! (置き場は [`crate::library`])。
//!
//! ```json
//! {"format":"aoto-preset","version":2,"payload":{"kind":"device","devices":[{"kind":"drive","bypassed":false,"params":{"drive_db":6.0,"distortion":"hard"}}]}}
//! ```
//!
//! - 値は、パラメータの名前 (`ParamId`) と値の組。`device-set-param` と同じ表 (`ParamId::descriptor`) で検査する。
//! - ID・トラック・パスは入らない: どのプロジェクトのどのトラックにも当てられる。
//! - サンプラーの音は、中身の指紋で指す (`sound`)。音そのものは、ライブラリの `sounds/` にある。
//! - チェーンのプリセットには、そのデバイスを動かす LFO も入る (`lfos`)。先は、並びの番号 (1 始まり) とパラメータで書く。チェーンの外の
//!   先 (音量・パン・センド) は入らない。中に先の残らない LFO は、入らない。
//! - チェーンのプリセットには、ラックも入る (`racks`)。中のデバイスは、LFO の先と同じ番号で指す。チェーンの名前・音量・ミュートも、
//!   マクロ (`macros`。名前・位置・先と範囲) も入る。
//!   決まりは、プロジェクトのラックと同じ 1 つの関数 ([`check_plan`]) が見る。
//! - ラックのプリセット (`"kind":"rack"`) は、ラック 1 つと、その中のデバイスだけのチェーンと同じ形。ラックの外のデバイスはない。版は上げない:
//!   ラックを読める aoto (版 3 から) は、知らない種類を「新しい aoto のもの」として断る。
//! - ドラムの音源には、パッドの表も入る (`pads`): 名前・ノート・強さ・鳴らし方の値と、1 枚ずつの音の指紋。決まりは、プロジェクトのパッドと
//!   同じ 1 つの関数 ([`check_pad_plans`]) が見る。パッドの名前は、付けた (か、取り込んだファイルの) 名前のまま入る。
//! - コンプレッサーの鍵 (ほかのトラック) は、持ち運べないので入らない。入れなかったことは残す (`key_left_out`)。
//!
//! # 前とあとの版
//!
//! - パラメータを足すとき、版は上げない: 書いていないパラメータは、表の既定値になる。
//! - 知らないパラメータ・種類・選択肢は、新しい aoto が書いたもの。読み飛ばすと違う音になるので、断る ([`PresetError::Newer`])。
//! - ほかの変え方をするときは [`STEPS`] に手順を足す ([`CURRENT_VERSION`] が上がる)。
//! - 書くときは、中身に要るいちばん古い版で書く ([`needed`]): 新しいものの入っていないプリセットは、古い aoto でも読める。

use std::collections::BTreeSet;

use aoto_core::{
    check_pad_plans, check_plan, AssetSource, Automation, ChainPart, Device, DeviceKind,
    DeviceSettings, Identity, Instrument, LfoError, LfoRate, LfoShape, MacroAim, MacroPlan, Pad,
    PadError, PadPlan, ParamError, ParamId, ParamValue, RackError, RackLane, RackPlan, Range,
    MAX_EFFECTS_PER_TRACK, MAX_LFOS_PER_TRACK, MAX_LFO_TARGETS, MAX_PADS_PER_TRACK,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::unique::Unique;

/// 封筒の `format` に書く印。
pub const FORMAT: &str = "aoto-preset";

/// 版 `n` (1 始まり) を `n + 1` として読めるか確かめる手順の並び。出したことのある手順は書き換えない。
const STEPS: [Step; 6] = [
    without_lfos,
    without_racks,
    without_macros,
    without_pads,
    without_exits,
    without_moving_sources,
];

type Step = fn(&Value) -> Result<(), PresetError>;

/// 版 1 → 2: チェーンに LFO が入るようになった。書き換えるところはない。版 1 に LFO はないので、あれば壊れている。
fn without_lfos(payload: &Value) -> Result<(), PresetError> {
    match payload.get("lfos") {
        Some(_) => Err(broken("the payload has an unknown field \"lfos\"")),
        None => Ok(()),
    }
}

/// 版 2 → 3: チェーンにラックが入るようになった。書き換えるところはない。版 2 にラックはないので、あれば壊れている。
fn without_racks(payload: &Value) -> Result<(), PresetError> {
    match payload.get("racks") {
        Some(_) => Err(broken("the payload has an unknown field \"racks\"")),
        None => Ok(()),
    }
}

/// 版 3 → 4: ラックにマクロが入るようになった。書き換えるところはない。版 3 にマクロはないので、あれば壊れている。
fn without_macros(payload: &Value) -> Result<(), PresetError> {
    let racks = payload.get("racks").and_then(Value::as_array);
    let mut racks = racks.into_iter().flatten();
    if racks.any(|own| own.get("macros").is_some()) {
        return Err(broken("a rack has an unknown field \"macros\""));
    }
    Ok(())
}

/// 版 4 → 5: ドラムの音源にパッドが入るようになった。書き換えるところはない。版 4 にパッドはないので、あれば壊れている。
fn without_pads(payload: &Value) -> Result<(), PresetError> {
    let devices = payload.get("devices").and_then(Value::as_array);
    let mut devices = devices.into_iter().flatten();
    if devices.any(|own| own.get("pads").is_some()) {
        return Err(broken("a device has an unknown field \"pads\""));
    }
    Ok(())
}

/// 版 5 → 6: パッドが、出るチェーンを名指しできるようになった。書き換えるところはない。版 5 に名指しはないので、あれば壊れている。
fn without_exits(payload: &Value) -> Result<(), PresetError> {
    let devices = payload.get("devices").and_then(Value::as_array);
    let pads = devices
        .into_iter()
        .flatten()
        .filter_map(|own| own.get("pads"));
    let mut pads = pads.filter_map(Value::as_array).flatten();
    if pads.any(|own| own.get("chain").is_some()) {
        return Err(broken("a pad has an unknown field \"chain\""));
    }
    Ok(())
}

/// 版 6 → 7: LFO が、音源の値 (FM の比・ずれ・深さ) を動かせるようになった。書き換えるところはない。版 6 の LFO は音源を動かせないので、
/// あれば壊れている。
fn without_moving_sources(payload: &Value) -> Result<(), PresetError> {
    let list = |own: &Value, key: &str| own.get(key).and_then(Value::as_array).cloned();
    let devices = list(payload, "devices").unwrap_or_default();
    let is_source = |target: &Value| {
        let device = target.get("device").and_then(Value::as_u64);
        let index = device.and_then(|own| usize::try_from(own.checked_sub(1)?).ok());
        let device = index.and_then(|index| devices.get(index));
        device.is_some_and(|own| own.get("kind").is_some_and(|kind| kind == "instrument"))
    };
    let lfos = list(payload, "lfos").unwrap_or_default();
    let mut targets = lfos.iter().filter_map(|own| list(own, "targets")).flatten();
    if targets.any(|own| is_source(&own)) {
        return Err(broken("an LFO moves the instrument"));
    }
    Ok(())
}

/// 読める、いちばん新しい版。
pub const CURRENT_VERSION: u64 = STEPS.len() as u64 + 1;

/// `preset` を書く版。音源を動かす LFO があるものだけ 7、チェーンを名指しするパッドがあるものだけ 6、パッドがあるものだけ 5。ほかは、ラックがなければ 2、マクロがなければ 3 のまま: 前の aoto が書いたものと 1 バイトも違わず、前の aoto でも読める。
fn needed(preset: &Preset) -> u64 {
    let mut pulls = preset.lfos().iter().flat_map(|own| &own.targets);
    if pulls.any(|own| own.param.device() == DeviceKind::Instrument) {
        return 7;
    }
    if preset.pads().iter().any(|pad| pad.chain.is_some()) {
        return 6;
    }
    if !preset.pads().is_empty() {
        return 5;
    }
    match preset.racks() {
        [] => 2,
        racks if racks.iter().all(|own| own.macros.is_empty()) => 3,
        _ => 4,
    }
}

/// 読む大きさの上限。いちばん大きいチェーンでも、この数分の 1。
pub const MAX_PRESET_BYTES: u64 = 256 * 1024;

/// プリセットの中身。
#[derive(Debug, Clone, PartialEq)]
pub enum Preset {
    Device(Box<PresetDevice>),
    /// 1 本のチェーン。ノートのデバイス、音源 (音源のあるトラックのものだけ)、エフェクトの順。
    Chain {
        devices: Vec<PresetDevice>,
        lfos: Vec<PresetLfo>,
        racks: Vec<RackPlan>,
    },
    /// ラック 1 つ。`devices` は、どれもその中のもの。番号は、ラックの中で数えたもの。
    Rack {
        devices: Vec<PresetDevice>,
        lfos: Vec<PresetLfo>,
        rack: RackPlan,
    },
}

/// プリセットの中の LFO 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct PresetLfo {
    pub shape: LfoShape,
    pub rate: LfoRate,
    pub phase: f32,
    pub seed: u32,
    /// 1 つはある。
    pub targets: Vec<PresetPull>,
}

/// LFO が動かす、チェーンの中のパラメータ 1 つ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetPull {
    /// デバイスの、プリセットの中の番号 (1 始まり)。
    pub device: usize,
    pub param: ParamId,
    pub depth: f32,
}

/// プリセットの中のデバイス 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct PresetDevice {
    pub bypassed: bool,
    /// 設定値。プロジェクトの中のものへの参照 (サンプル、鍵) は、いつも空。
    pub settings: DeviceSettings,
    /// 音源の、サンプラーの音。
    pub sound: Option<AssetSource>,
    /// コンプレッサーに、ほかのトラックの鍵が付いていた (持ち運べないので、入っていない)。
    pub key_left_out: bool,
    /// ドラムの音源の、パッドの表。ノートの順、同じノートなら弱いほうから。ドラムでなければ空。
    pub pads: Vec<PresetPad>,
}

/// プリセットの中のパッド 1 枚。
#[derive(Debug, Clone, PartialEq)]
pub struct PresetPad {
    pub plan: PadPlan,
    pub sound: Option<AssetSource>,
    /// 名指しするチェーンの、音源のすぐうしろのラックの中の番号 (1 始まり)。チェーン全体のプリセットだけ。
    pub chain: Option<usize>,
}

/// プリセットとして読めない理由。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PresetError {
    /// 新しい aoto が書いたもの。
    #[error("it was made by a newer aoto ({0}). Update aoto to use it")]
    Newer(String),
    #[error("it is not an aoto preset ({0})")]
    Broken(String),
    #[error("it is not a valid aoto preset: {0}")]
    Value(#[from] ParamError),
    #[error("it is not a valid aoto preset: {0}")]
    Lfo(#[from] LfoError),
    /// 理由の中の番号は、プリセットの中で数えたもの。
    #[error("it is not a valid aoto preset: {}", counted(.0))]
    Rack(#[from] RackError),
    /// 理由の中の番号は、プリセットの中で数えたもの。
    #[error("it is not a valid aoto preset: {}", .0.to_string().replace("id:", ""))]
    Pads(#[from] PadError),
}

/// [`check_plan`] の理由。ファイルに ID はないので、ID の印を外して、番号として見せる (理由は、名前を引かない)。
fn counted(error: &RackError) -> String {
    let text = error.to_string().replace("id:", "");
    if matches!(
        error,
        RackError::TooManyMacroTargets { .. }
            | RackError::LongMacroName { .. }
            | RackError::MacroValue { .. }
            | RackError::MacroOutside { .. }
            | RackError::MacroParam { .. }
            | RackError::MacroNotLinear { .. }
            | RackError::MacroRange { .. }
            | RackError::MacroUnsorted { .. }
    ) {
        return format!("{text} (macros are counted across all racks)");
    }
    if matches!(error, RackError::Gain { .. } | RackError::LongName { .. }) {
        return format!("{text} (chains are counted across all racks)");
    }
    text
}

fn broken(problem: impl Into<String>) -> PresetError {
    PresetError::Broken(brief(&problem.into()))
}

fn newer(what: impl Into<String>) -> PresetError {
    PresetError::Newer(brief(&what.into()))
}

/// 理由に書く長さの上限 (文字)。
const MAX_REASON: usize = 200;

/// 人に見せる理由。ファイルや依頼の中身が入りうるので、長ければ切る: 一覧は、理由をいくつも並べる。
pub(crate) fn brief(text: &str) -> String {
    match text.char_indices().nth(MAX_REASON) {
        Some((end, _)) => format!("{}...", text.get(..end).unwrap_or_default()),
        None => text.to_owned(),
    }
}

/// プリセットの音に付ける名前。中身の指紋だけから作る: もとの名前には、利用者の名前やフォルダが入っていることがある。
fn sound_name(content: &Identity) -> String {
    let print = content.sha256();
    format!("sound-{}.wav", print.get(..8).unwrap_or_default())
}

impl PresetDevice {
    /// プロジェクトの `device` の設定。`sound` は、そのサンプラーの音。
    #[must_use]
    pub fn of(device: &Device, sound: Option<AssetSource>) -> Self {
        let mut settings = DeviceSettings::default_of(device.kind());
        for param in device.kind().params() {
            if let Some(value) = device.settings.get(*param) {
                // プロジェクトの値は、どれも同じ表の検査を通っている。
                let _ = settings.set(*param, value);
            }
        }
        Self {
            bypassed: device.bypassed,
            settings,
            sound,
            key_left_out: device.settings.key().is_some(),
            pads: Vec::new(),
        }
    }

    /// ドラムの音源か。
    #[must_use]
    pub fn is_drums(&self) -> bool {
        self.settings.get(ParamId::Instrument) == Some(Instrument::Drums.into())
    }

    fn part(&self) -> ChainPart {
        self.settings.kind().part()
    }
}

impl Preset {
    #[must_use]
    pub const fn racks(&self) -> &[RackPlan] {
        match self {
            Self::Device(_) => &[],
            Self::Chain { racks, .. } => racks.as_slice(),
            Self::Rack { rack, .. } => std::slice::from_ref(rack),
        }
    }

    #[must_use]
    pub fn devices(&self) -> &[PresetDevice] {
        match self {
            Self::Device(device) => std::slice::from_ref(&**device),
            Self::Chain { devices, .. } | Self::Rack { devices, .. } => devices,
        }
    }

    #[must_use]
    pub fn lfos(&self) -> &[PresetLfo] {
        match self {
            Self::Device(_) => &[],
            Self::Chain { lfos, .. } | Self::Rack { lfos, .. } => lfos,
        }
    }

    /// サンプラーの音。音源は 1 つまでなので、多くて 1 つ。
    #[must_use]
    pub fn sound(&self) -> Option<&AssetSource> {
        self.devices().iter().find_map(|own| own.sound.as_ref())
    }

    /// パッドの表。
    #[must_use]
    pub fn pads(&self) -> &[PresetPad] {
        let mut devices = self.devices().iter();
        devices
            .find(|own| !own.pads.is_empty())
            .map_or(&[], |own| &own.pads)
    }

    /// 要る音すべて。同じ中身は 1 度だけ: サンプラーの音、パッドの音の順。
    #[must_use]
    pub fn sounds(&self) -> Vec<&AssetSource> {
        let mut seen = BTreeSet::new();
        let pads = self.pads().iter().filter_map(|pad| pad.sound.as_ref());
        let all = self.sound().into_iter().chain(pads);
        all.filter(|sound| seen.insert(sound.content)).collect()
    }

    /// 音源が入っているか。
    #[must_use]
    pub fn plays(&self) -> bool {
        self.devices()
            .iter()
            .any(|own| own.part() == ChainPart::Instrument)
    }

    /// チェーンとして並べられるか。プロジェクトのチェーンと同じ決まり。
    fn check(&self) -> Result<(), PresetError> {
        let devices = self.devices();
        let instruments = devices
            .iter()
            .filter(|own| own.part() == ChainPart::Instrument);
        let bypassed = instruments.clone().any(|own| own.bypassed);
        let instruments = instruments.count();
        if instruments > 1 || bypassed {
            return Err(broken("a chain has at most one instrument, not bypassed"));
        }
        if devices.len() - instruments > MAX_EFFECTS_PER_TRACK {
            return Err(broken("it has more devices than a chain can hold"));
        }
        let notes = devices.iter().any(|own| own.part() == ChainPart::Notes);
        if !matches!(self, Self::Device(_)) && notes && instruments == 0 {
            return Err(broken("it has note devices but no instrument"));
        }
        if !devices.is_sorted_by_key(PresetDevice::part) {
            return Err(broken(
                "a chain is note devices, then the instrument, then effects",
            ));
        }
        let settings: Vec<DeviceSettings> = devices.iter().map(|own| own.settings).collect();
        check_plan(&settings, self.racks())?;
        for own in devices {
            if !own.pads.is_empty() && !own.is_drums() {
                return Err(broken("only the drums have pads"));
            }
            check_pad_plans(own.pads.iter().map(|pad| &pad.plan))?;
        }
        self.check_exits()?;
        if let Self::Rack { devices, rack, .. } = self {
            // 中のデバイスがどれも違うことは、上の決まりが見た。
            let held: usize = rack.chains.iter().map(|own| own.devices.len()).sum();
            if held != devices.len() {
                return Err(broken("a rack preset has a device outside its rack"));
            }
        }
        // 鍵はファイルに入らないので、上の決まりからは見えない。
        let lanes = self.racks().iter().flat_map(|rack| &rack.chains);
        let mut inside = lanes.flat_map(|lane| &lane.devices);
        let keyed = |place: &usize| {
            let own = place.checked_sub(1).and_then(|at| devices.get(at));
            own.is_some_and(|own| own.key_left_out)
        };
        if inside.any(keyed) {
            return Err(broken("a compressor in a rack has no key to leave out"));
        }
        Ok(())
    }

    /// パッドの名指しするチェーンが、音源のすぐうしろのラックにあるか。
    fn check_exits(&self) -> Result<(), PresetError> {
        let mut devices = self.devices().iter();
        let source = devices.position(|own| own.part() == ChainPart::Instrument);
        // 番号は 1 始まり: 音源の次は、位置 + 2。
        let first = source.map(|at| at + 2);
        let mut racks = self.racks().iter();
        let rack = racks.find(|rack| {
            let devices = rack.chains.iter().flat_map(|own| &own.devices);
            devices.min().copied() == first
        });
        let chains = rack.map_or(0, |rack| rack.chains.len());
        let mut named = self.pads().iter().filter_map(|pad| pad.chain);
        if named.any(|chain| chain == 0 || chain > chains) {
            return Err(broken(
                "a pad names a chain that is not in the rack behind the instrument",
            ));
        }
        Ok(())
    }
}

/// ファイルに書く中身。
#[must_use]
pub fn encode(preset: &Preset) -> String {
    let devices: Vec<Value> = preset.devices().iter().map(encode_device).collect();
    let kind = match preset {
        Preset::Device(_) => "device",
        Preset::Chain { .. } => "chain",
        Preset::Rack { .. } => "rack",
    };
    let mut payload = json!({ "kind": kind, "devices": devices });
    let lfos: Vec<Value> = preset.lfos().iter().map(encode_lfo).collect();
    if let (Some(payload), false) = (payload.as_object_mut(), lfos.is_empty()) {
        payload.insert("lfos".to_owned(), lfos.into());
    }
    let racks: Vec<Value> = preset.racks().iter().map(encode_rack).collect();
    if let (Some(payload), false) = (payload.as_object_mut(), racks.is_empty()) {
        payload.insert("racks".to_owned(), racks.into());
    }
    json!({ "format": FORMAT, "version": needed(preset), "payload": payload }).to_string()
}

fn encode_rack(rack: &RackPlan) -> Value {
    let RackPlan { chains, macros } = rack;
    let chains = chains.iter().map(|own| {
        let RackLane {
            name,
            gain_db,
            muted,
            devices,
        } = own;
        json!({ "name": name, "gain_db": gain_db, "muted": muted, "devices": devices })
    });
    let mut fields = Map::new();
    fields.insert("chains".to_owned(), chains.collect());
    if !macros.is_empty() {
        fields.insert(
            "macros".to_owned(),
            macros.iter().map(encode_macro).collect(),
        );
    }
    Value::Object(fields)
}

fn encode_macro(own: &MacroPlan) -> Value {
    let MacroPlan {
        name,
        value,
        targets,
    } = own;
    let targets = targets.iter().map(|own| {
        let MacroAim {
            device,
            param,
            from,
            to,
        } = own;
        json!({ "device": device, "param": param.name(), "from": from, "to": to })
    });
    json!({ "name": name, "value": value, "targets": targets.collect::<Vec<_>>() })
}

fn encode_lfo(lfo: &PresetLfo) -> Value {
    let PresetLfo {
        shape,
        rate,
        phase,
        seed,
        targets,
    } = lfo;
    let targets = targets
        .iter()
        .map(|own| json!({ "device": own.device, "param": own.param.name(), "depth": own.depth }));
    let targets: Vec<Value> = targets.collect();
    json!({ "shape": shape, "rate": rate, "phase": phase, "seed": seed, "targets": targets })
}

fn encode_device(device: &PresetDevice) -> Value {
    let kind = device.settings.kind();
    let params = kind.params().iter().filter_map(|param| {
        let value = device.settings.get(*param)?;
        // シンセの値は、既定なら書かない: 使わないプリセットは、それを知らない aoto でも読める。
        let later = ["fm_", "wt_", "an_"]
            .iter()
            .any(|own| param.name().starts_with(own));
        if later && value == param.descriptor().default {
            return None;
        }
        Some((param.name().to_owned(), json!(value)))
    });
    let mut fields = Map::new();
    fields.insert("kind".to_owned(), kind.name().into());
    fields.insert("bypassed".to_owned(), device.bypassed.into());
    fields.insert("params".to_owned(), Value::Object(params.collect()));
    if let Some(sound) = &device.sound {
        fields.insert("sound".to_owned(), encode_sound(sound));
    }
    if !device.pads.is_empty() {
        let pads = device.pads.iter().map(encode_pad);
        fields.insert("pads".to_owned(), pads.collect());
    }
    if device.key_left_out {
        fields.insert("key_left_out".to_owned(), true.into());
    }
    Value::Object(fields)
}

fn encode_sound(sound: &AssetSource) -> Value {
    let AssetSource {
        name: _,
        content,
        channels,
        sample_rate,
        frames,
    } = sound;
    json!({ "content": content, "channels": channels, "sample_rate": sample_rate, "frames": frames })
}

fn encode_pad(pad: &PresetPad) -> Value {
    let PresetPad { plan, sound, chain } = pad;
    let params = Pad::params().filter_map(|param| {
        let value = plan.get(param)?;
        Some((param.name().to_owned(), json!(value)))
    });
    let (low, high) = plan.strengths();
    let mut fields = Map::new();
    fields.insert("name".to_owned(), plan.name().into());
    fields.insert("note".to_owned(), plan.note().into());
    fields.insert("low".to_owned(), low.into());
    fields.insert("high".to_owned(), high.into());
    fields.insert("params".to_owned(), Value::Object(params.collect()));
    if let Some(sound) = sound {
        fields.insert("sound".to_owned(), encode_sound(sound));
    }
    if let Some(chain) = chain {
        fields.insert("chain".to_owned(), (*chain).into());
    }
    Value::Object(fields)
}

/// ファイルの中身を読む。
///
/// # Errors
///
/// JSON でない、形が違う、知らない項目がある、値が範囲の外、新しい aoto のもの。
pub fn decode(text: &str) -> Result<Preset, PresetError> {
    let document: Unique = serde_json::from_str(text).map_err(|error| broken(error.to_string()))?;
    let mut envelope = Fields::of(document.0, "the file")?;
    if envelope.take("format")? != FORMAT {
        return Err(broken("the format is not \"aoto-preset\""));
    }
    let version = envelope.take("version")?;
    let version = version
        .as_u64()
        .filter(|version| *version >= 1)
        .ok_or_else(|| broken("the version must be a whole number from 1"))?;
    // 新しい版の封筒には、知らない項目があるかもしれない。ほかの何よりも先に版を見る。
    if version > CURRENT_VERSION {
        return Err(newer(format!(
            "preset format version {version}, and this aoto reads up to {CURRENT_VERSION}"
        )));
    }
    let payload = envelope.take("payload")?;
    envelope.end()?;
    let done = usize::try_from(version - 1).unwrap_or(usize::MAX);
    for step in STEPS.iter().skip(done) {
        step(&payload)?;
    }
    let mut payload = Fields::of(payload, "the payload")?;
    let kind = payload.take("kind")?;
    let Value::Array(devices) = payload.take("devices")? else {
        return Err(broken("the devices are not a list"));
    };
    let lfos = payload.maybe("lfos");
    let racks = payload.maybe("racks");
    payload.end()?;
    // 長い並びは、1 つずつ読む前に断る。
    if devices.len() > MAX_EFFECTS_PER_TRACK + 1 {
        return Err(broken("it has more devices than a chain can hold"));
    }
    let devices = devices.into_iter().map(decode_device);
    let mut devices = devices.collect::<Result<Vec<_>, _>>()?;
    let preset = match kind.as_str() {
        Some(own @ ("chain" | "rack")) => {
            let lfos = lfos.map_or_else(|| Ok(Vec::new()), |lfos| decode_lfos(lfos, &devices))?;
            let mut racks =
                racks.map_or_else(|| Ok(Vec::new()), |racks| decode_racks(racks, &devices))?;
            if own == "chain" {
                Preset::Chain {
                    devices,
                    lfos,
                    racks,
                }
            } else {
                let (Some(rack), true) = (racks.pop(), racks.is_empty()) else {
                    return Err(broken("a rack preset holds exactly one rack"));
                };
                Preset::Rack {
                    devices,
                    lfos,
                    rack,
                }
            }
        }
        Some("device") if racks.is_some() => return Err(broken("a device preset has no racks")),
        Some("device") if lfos.is_some() => return Err(broken("a device preset has no LFOs")),
        Some("device") => match (devices.pop(), devices.is_empty()) {
            (Some(device), true) => Preset::Device(Box::new(device)),
            _ => return Err(broken("a device preset holds exactly one device")),
        },
        Some(kind) => return Err(newer(format!("a preset of kind {kind:?}"))),
        None => return Err(broken("the kind is not a name")),
    };
    preset.check()?;
    Ok(preset)
}

/// 形だけを読む。決まりは [`Preset::check`] が見る。
fn decode_racks(value: Value, devices: &[PresetDevice]) -> Result<Vec<RackPlan>, PresetError> {
    let racks = list(value, "the racks")?;
    let racks = racks.into_iter().map(|own| {
        let mut fields = Fields::of(own, "a rack")?;
        let chains = list(fields.take("chains")?, "the chains of a rack")?;
        let macros = fields.maybe("macros");
        let macros = macros.map_or_else(|| Ok(Vec::new()), |own| list(own, "the macros of a rack"));
        fields.end()?;
        let chains = chains.into_iter().map(decode_lane);
        Ok(RackPlan {
            chains: chains.collect::<Result<_, PresetError>>()?,
            macros: (macros?.into_iter())
                .map(|own| decode_macro(own, devices))
                .collect::<Result<_, PresetError>>()?,
        })
    });
    racks.collect()
}

fn decode_lane(value: Value) -> Result<RackLane, PresetError> {
    fn part<T: for<'a> Deserialize<'a>>(fields: &mut Fields, key: &str) -> Result<T, PresetError> {
        let value = fields.take(key)?;
        T::deserialize(value)
            .map_err(|error| broken(format!("the {key} of a chain of a rack: {error}")))
    }
    let mut fields = Fields::of(value, "a chain of a rack")?;
    let gain_db: f32 = part(&mut fields, "gain_db")?;
    let lane = RackLane {
        name: part(&mut fields, "name")?,
        // -0.0 は、コマンドと同じく 0.0 になる。
        gain_db: gain_db + 0.0,
        muted: part(&mut fields, "muted")?,
        devices: part(&mut fields, "devices")?,
    };
    fields.end()?;
    Ok(lane)
}

/// 知らないパラメータは、新しい aoto のもの。チェーンにいないデバイスは、どのパラメータかも分からないので、ここで断る。
fn decode_macro(value: Value, devices: &[PresetDevice]) -> Result<MacroPlan, PresetError> {
    fn part<T: for<'a> Deserialize<'a>>(fields: &mut Fields, key: &str) -> Result<T, PresetError> {
        let value = fields.take(key)?;
        T::deserialize(value).map_err(|error| broken(format!("the {key} of a macro: {error}")))
    }
    let mut fields = Fields::of(value, "a macro")?;
    let targets = list(fields.take("targets")?, "the targets of a macro")?;
    let value: f32 = part(&mut fields, "value")?;
    let name = part(&mut fields, "name")?;
    fields.end()?;
    let targets = targets.into_iter().map(|target| {
        let mut fields = Fields::of(target, "a target of a macro")?;
        let device: usize = part(&mut fields, "device")?;
        let param: String = part(&mut fields, "param")?;
        let (from, to): (f32, f32) = (part(&mut fields, "from")?, part(&mut fields, "to")?);
        fields.end()?;
        let own = device.checked_sub(1).and_then(|index| devices.get(index));
        let own = own.ok_or_else(|| broken("a macro turns a device that is not in the chain"))?;
        Ok(MacroAim {
            device,
            param: param_of(own.settings.kind(), &param)?,
            // -0.0 は、コマンドと同じく 0.0 になる。
            from: from + 0.0,
            to: to + 0.0,
        })
    });
    Ok(MacroPlan {
        name,
        value: value + 0.0,
        targets: targets.collect::<Result<_, PresetError>>()?,
    })
}

/// `kind` の、`name` という名前のパラメータ。
fn param_of(kind: DeviceKind, name: &str) -> Result<ParamId, PresetError> {
    let param = kind.params().iter().find(|param| param.name() == name);
    param
        .copied()
        .ok_or_else(|| newer(format!("a parameter {name:?} of the device {kind}")))
}

fn list(value: Value, what: &str) -> Result<Vec<Value>, PresetError> {
    match value {
        Value::Array(own) => Ok(own),
        _ => Err(broken(format!("{what} are not a list"))),
    }
}

fn decode_lfos(value: Value, devices: &[PresetDevice]) -> Result<Vec<PresetLfo>, PresetError> {
    let Value::Array(lfos) = value else {
        return Err(broken("the lfos are not a list"));
    };
    let found = lfos.len();
    if found > MAX_LFOS_PER_TRACK {
        return Err(LfoError::TooMany { found }.into());
    }
    let lfos = lfos.into_iter();
    lfos.map(|own| decode_lfo(own, devices)).collect()
}

/// 知らない形と知らない速さは、新しい aoto のもの。
fn decode_lfo(value: Value, devices: &[PresetDevice]) -> Result<PresetLfo, PresetError> {
    fn part<T: for<'a> Deserialize<'a>>(fields: &mut Fields, key: &str) -> Result<T, PresetError> {
        let value = fields.take(key)?;
        T::deserialize(value).map_err(|error| broken(format!("the {key} of an LFO: {error}")))
    }
    let mut fields = Fields::of(value, "an LFO")?;
    let shape = fields.take("shape")?;
    let shape =
        LfoShape::deserialize(&shape).map_err(|_| newer(format!("an LFO of the shape {shape}")))?;
    let Value::Array(targets) = fields.take("targets")? else {
        return Err(broken("the targets of an LFO are not a list"));
    };
    let found = targets.len();
    if found > MAX_LFO_TARGETS {
        return Err(LfoError::TooManyTargets { found }.into());
    }
    let mut pulls: Vec<PresetPull> = Vec::new();
    for target in targets {
        let mut fields = Fields::of(target, "a target of an LFO")?;
        let device: usize = part(&mut fields, "device")?;
        let name: String = part(&mut fields, "param")?;
        let depth: f32 = part(&mut fields, "depth")?;
        fields.end()?;
        let own = device.checked_sub(1).and_then(|index| devices.get(index));
        let own = own.ok_or_else(|| broken("an LFO moves a device that is not in the chain"))?;
        let param = param_of(own.settings.kind(), &name)?;
        if param.descriptor().automation != Automation::Linear {
            return Err(broken(format!("an LFO cannot move {param}")));
        }
        if !(-1.0..=1.0).contains(&depth) {
            return Err(LfoError::Depth { found: depth }.into());
        }
        if pulls
            .iter()
            .any(|own| (own.device, own.param) == (device, param))
        {
            return Err(broken(format!("an LFO moves {param} twice")));
        }
        pulls.push(PresetPull {
            device,
            param,
            depth,
        });
    }
    if pulls.is_empty() {
        return Err(broken("an LFO moves nothing"));
    }
    let own = PresetLfo {
        shape,
        rate: part(&mut fields, "rate")?,
        phase: part(&mut fields, "phase")?,
        seed: part(&mut fields, "seed")?,
        targets: pulls,
    };
    fields.end()?;
    own.rate.check()?;
    if !(0.0..=1.0).contains(&own.phase) {
        return Err(LfoError::Phase { found: own.phase }.into());
    }
    Ok(own)
}

fn decode_device(value: Value) -> Result<PresetDevice, PresetError> {
    let mut fields = Fields::of(value, "a device")?;
    let kind = fields.take("kind")?;
    let name = kind
        .as_str()
        .ok_or_else(|| broken("the kind of a device is not a name"))?;
    let kind = DeviceKind::ALL.into_iter().find(|kind| kind.name() == name);
    let kind = kind.ok_or_else(|| newer(format!("a device of kind {name:?}")))?;
    let bypassed = fields.take("bypassed")?;
    let bypassed = bypassed
        .as_bool()
        .ok_or_else(|| broken("bypassed is not true or false"))?;
    let Value::Object(params) = fields.take("params")? else {
        return Err(broken("the params are not an object"));
    };
    let mut settings = DeviceSettings::default_of(kind);
    for (name, value) in params {
        let param = param_of(kind, &name)?;
        settings.set(param, decode_value(param, &value)?)?;
    }
    let sound = fields.maybe("sound").map(decode_sound).transpose()?;
    if sound.is_some() && kind != DeviceKind::Instrument {
        return Err(broken(format!("a {kind} device has no sound")));
    }
    let pads = fields.maybe("pads").map(decode_pads).transpose()?;
    let key_left_out = match fields.maybe("key_left_out") {
        None => false,
        Some(Value::Bool(true)) if kind == DeviceKind::Compressor => true,
        Some(_) => return Err(broken("key_left_out goes with a compressor, and is true")),
    };
    fields.end()?;
    Ok(PresetDevice {
        bypassed,
        settings,
        sound,
        key_left_out,
        pads: pads.unwrap_or_default(),
    })
}

/// 形だけを読む。決まりは [`Preset::check`] が見る。書く側は、パッドがなければ項目ごと書かない。
fn decode_pads(value: Value) -> Result<Vec<PresetPad>, PresetError> {
    let pads = list(value, "the pads")?;
    // 長い並びは、1 つずつ読む前に断る。
    if pads.len() > MAX_PADS_PER_TRACK {
        return Err(PadError::TooMany.into());
    }
    if pads.is_empty() {
        return Err(broken("the list of pads is empty"));
    }
    pads.into_iter().map(decode_pad).collect()
}

/// 知らないパラメータは、新しい aoto のもの。
fn decode_pad(value: Value) -> Result<PresetPad, PresetError> {
    fn part<T: for<'a> Deserialize<'a>>(fields: &mut Fields, key: &str) -> Result<T, PresetError> {
        let value = fields.take(key)?;
        T::deserialize(value).map_err(|error| broken(format!("the {key} of a pad: {error}")))
    }
    let mut fields = Fields::of(value, "a pad")?;
    let Value::Object(params) = fields.take("params")? else {
        return Err(broken("the params of a pad are not an object"));
    };
    let strengths = (part(&mut fields, "low")?, part(&mut fields, "high")?);
    let name = part(&mut fields, "name")?;
    let mut plan = PadPlan::new(name, part(&mut fields, "note")?, strengths);
    for (name, value) in params {
        let param = Pad::params().find(|param| param.name() == name);
        let param = param.ok_or_else(|| newer(format!("a parameter {name:?} of a pad")))?;
        plan.set(param, decode_value(param, &value)?)?;
    }
    let sound = fields.maybe("sound").map(decode_sound).transpose()?;
    let chain = fields.maybe("chain").map(usize::deserialize).transpose();
    let chain = chain.map_err(|error| broken(format!("the chain of a pad: {error}")))?;
    fields.end()?;
    Ok(PresetPad { plan, sound, chain })
}

/// 音。名前は書いていない ([`sound_name`])。あれば、知らない項目として断る。
fn decode_sound(value: Value) -> Result<AssetSource, PresetError> {
    fn part<T: for<'a> Deserialize<'a>>(fields: &mut Fields, key: &str) -> Result<T, PresetError> {
        let value = fields.take(key)?;
        T::deserialize(value).map_err(|error| broken(format!("the {key} of the sound: {error}")))
    }
    let mut fields = Fields::of(value, "the sound")?;
    let content = part(&mut fields, "content")?;
    let sound = AssetSource {
        name: sound_name(&content),
        content,
        channels: part(&mut fields, "channels")?,
        sample_rate: part(&mut fields, "sample_rate")?,
        frames: part(&mut fields, "frames")?,
    };
    fields.end()?;
    sound.check().map_err(|error| broken(error.to_string()))?;
    Ok(sound)
}

fn decode_value(param: ParamId, value: &Value) -> Result<ParamValue, PresetError> {
    let descriptor = param.descriptor();
    let value = match (value, descriptor.range) {
        (Value::Number(_), _) => {
            let number = f32::deserialize(value).map_err(|error| broken(error.to_string()))?;
            ParamValue::Number(number)
        }
        (Value::String(name), Range::Choice { choices }) => {
            let known = choices
                .iter()
                .find(|choice| choice.choice_name() == Some(name));
            *known.ok_or_else(|| newer(format!("{param} set to {name:?}")))?
        }
        _ => {
            return Err(broken(format!(
                "{param} must be {}, found {value}",
                descriptor.allowed()
            )))
        }
    };
    Ok(descriptor.canonical(value))
}

/// 項目を 1 つずつ取り出し、残りがないことまで確かめるオブジェクト。
struct Fields {
    fields: Map<String, Value>,
    what: &'static str,
}

impl Fields {
    fn of(value: Value, what: &'static str) -> Result<Self, PresetError> {
        match value {
            Value::Object(fields) => Ok(Self { fields, what }),
            _ => Err(broken(format!("{what} is not a JSON object"))),
        }
    }

    fn maybe(&mut self, key: &str) -> Option<Value> {
        self.fields.remove(key)
    }

    fn take(&mut self, key: &str) -> Result<Value, PresetError> {
        let what = self.what;
        self.maybe(key)
            .ok_or_else(|| broken(format!("{what} has no {key}")))
    }

    fn end(self) -> Result<(), PresetError> {
        match self.fields.keys().next() {
            Some(key) => Err(broken(format!(
                "{} has an unknown field {key:?}",
                self.what
            ))),
            None => Ok(()),
        }
    }
}

/// aoto に入っているプリセットの名前の始まり。`:` は利用者の付ける名前に使えないので、ぶつからない。
pub const FACTORY: &str = "factory:";

/// aoto に入っているプリセット。どれも aoto のデバイスだけで、録音した音は使わない。
pub const FACTORY_PRESETS: [(&str, &str); 20] = [
    (
        "factory:AN Buzz Saw",
        include_str!("factory/an-buzz-saw.aotopreset"),
    ),
    (
        "factory:AN Howl",
        include_str!("factory/an-howl.aotopreset"),
    ),
    (
        "factory:AN Rust Bass",
        include_str!("factory/an-rust-bass.aotopreset"),
    ),
    (
        "factory:AN Steam",
        include_str!("factory/an-steam.aotopreset"),
    ),
    (
        "factory:Acid Saw",
        include_str!("factory/acid-saw.aotopreset"),
    ),
    (
        "factory:Deep Kick",
        include_str!("factory/deep-kick.aotopreset"),
    ),
    (
        "factory:Dub Delay",
        include_str!("factory/dub-delay.aotopreset"),
    ),
    (
        "factory:Dusty Hat",
        include_str!("factory/dusty-hat.aotopreset"),
    ),
    (
        "factory:FM Bell",
        include_str!("factory/fm-bell.aotopreset"),
    ),
    (
        "factory:FM Growl",
        include_str!("factory/fm-growl.aotopreset"),
    ),
    (
        "factory:FM Noise Wall",
        include_str!("factory/fm-noise-wall.aotopreset"),
    ),
    (
        "factory:FM Rubber Bass",
        include_str!("factory/fm-rubber-bass.aotopreset"),
    ),
    (
        "factory:FM Torn Metal",
        include_str!("factory/fm-torn-metal.aotopreset"),
    ),
    (
        "factory:Hard Kick",
        include_str!("factory/hard-kick.aotopreset"),
    ),
    (
        "factory:Master Ceiling",
        include_str!("factory/master-ceiling.aotopreset"),
    ),
    (
        "factory:WT Dead Channel",
        include_str!("factory/wt-dead-channel.aotopreset"),
    ),
    (
        "factory:WT Iron Teeth",
        include_str!("factory/wt-iron-teeth.aotopreset"),
    ),
    (
        "factory:WT Sync Scream",
        include_str!("factory/wt-sync-scream.aotopreset"),
    ),
    (
        "factory:WT Throat",
        include_str!("factory/wt-throat.aotopreset"),
    ),
    (
        "factory:Wide Room",
        include_str!("factory/wide-room.aotopreset"),
    ),
];
