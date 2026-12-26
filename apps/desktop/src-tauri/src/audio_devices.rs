//! 音声デバイスの層。出力と入力のデバイスを並べ、流れを開く。それだけ。
//!
//! 何を開くか・開けなかったらどうするか・いつ開き直すか・何を知らせるかは、ここでは決めない
//! (`audio_control` の、デバイスなしで検査できる関数と状態機械が決める)。この層の実装は 2 つ:
//!
//! - [`Cpal`]: 本物 (cpal の薄い包み)。
//! - `mock::Mock`: テスト用。どのテストもこちらを使い、本物のデバイスは開かない。
//!
//! 流れが動いているあいだの知らせ (デバイスがいなくなった、設定が無効になった、既定の出力が替わった、
//! 処理が間に合わなかった) は、[`Backend::open`] に渡した [`Link`] の `faults` に数として届く。
//!
//! # デバイスの層が知らせてこないこと (cpal 0.18 の `CoreAudio`)
//!
//! - **既定の出力として開いた流れには、デバイスのレートが外から変えられたことが届かない** (見張っているのは、既定の
//!   出力が替わったことと、処理が間に合わなかったこと。レートを見張るのは、固定して開いた流れだけ)。だから、制御側が、
//!   刻みのたびに [`Stream::device_shape`] を読んで、自分で比べる (デバイス 1 つの性質を読むだけで、一覧は調べない)。
//! - **チャンネル数が外から変えられたこと (機器セットの組み替え) は、どの流れにも届かない。** これも、同じところで比べる。
//! - **流れを開いている最中 (見張りを始める前) に既定の出力が替わっても、届かない。** 制御側が、開いたあとで
//!   [`Backend::default_output`] を 1 度確かめる。
//! - **流れの取っ手を捨てても、コールバックがすぐ壊されるとは限らない** (`audio.rs` の「流れを止めるとき」)。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aoto_ipc::{AudioDevice, AudioFailure, BufferRange, InputDevice};
use aoto_recording::{Microphone, Speaker};

use crate::audio::{Fault, Link, Renderer};
use crate::audio_input::{InputConfig, InputLink, InputStream, Listener, Opening};
use crate::live::Moment;

/// 開く流れ。どの項目も、[`Backend::devices`] が返した一覧から決めたもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenConfig {
    /// デバイスの `id` ([`AudioDevice::id`])。
    pub device: String,
    /// システムの既定の出力として開く。そのデバイスが、開くときにも既定でなければ開かない。
    pub as_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
    /// バッファの大きさ (フレーム数)。`None` なら、デバイスの既定。
    pub buffer: Option<u32>,
}

/// 流れを開けなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenError {
    pub failure: AudioFailure,
    /// 人が読む説明 (デバイスの層の言葉)。
    pub detail: String,
}

impl OpenError {
    pub fn new(failure: AudioFailure, detail: impl Into<String>) -> Self {
        Self {
            failure,
            detail: detail.into(),
        }
    }
}

/// デバイスの、いまの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub sample_rate: u32,
    pub channels: u16,
}

/// 開いた流れ。捨てると、デバイスの層に、止めるよう頼んだことになる。コールバックが、いつ・どのスレッドで壊されるかは、
/// デバイスの層しだい (止まったことは、[`Link::stopped`] で確かめる)。
pub trait Stream: Send {
    /// 実際のバッファの大きさ (フレーム数)。分からなければ `None`。
    fn buffer_frames(&self) -> Option<u32>;

    /// この流れのデバイスの、いまのサンプルレートとチャンネル数。読めなければ `None`。
    /// 刻みのたびに呼ばれる: デバイス 1 つの性質を読むだけにする (一覧を調べない)。
    fn device_shape(&self) -> Option<Shape>;
}

/// 音声デバイスの層。
pub trait Backend: Send {
    /// いまの出力デバイスと、それぞれで選べるもの。呼ぶたびに調べ直す。
    ///
    /// # Errors
    ///
    /// 一覧を取れないとき (説明の文)。
    fn devices(&mut self) -> Result<Vec<AudioDevice>, String>;

    /// いまの、システムの既定の出力の `id`。無ければ `None`。一覧は調べない (既定のデバイスを 1 つ尋ねるだけ)。
    fn default_output(&mut self) -> Option<String>;

    /// `config` の流れを開いて、動かす。データのコールバックは `renderer` を、エラーのコールバックは `link.faults` を呼ぶ。
    ///
    /// # Errors
    ///
    /// 開けないとき。`renderer` は、ここで (呼んだスレッドで) 捨てられる。
    fn open(
        &mut self,
        config: &OpenConfig,
        renderer: Renderer,
        link: Arc<Link>,
    ) -> Result<Box<dyn Stream>, OpenError>;

    /// いまの入力デバイス。呼ぶたびに調べ直す。入力は開かない (OS に、マイクを使う許可を求めない)。
    ///
    /// # Errors
    ///
    /// 一覧を取れないとき (説明の文)。
    fn input_devices(&mut self) -> Result<Vec<InputDevice>, String>;

    /// `config` の入力を開き始める。**待たない**: OS が許可を尋ねているあいだ、開くことが返ってこない場合がある。
    ///
    /// 開けたら、コールバックが `listener` を呼ぶ。開けなかったら `link` に言う ([`InputLink::fail`])。開いたあとの知らせと、
    /// デバイスのレートかチャンネル数が変わったことは、`link.faults` に届く。
    /// 取っ手を捨てると閉じる。まだ開いている途中なら、開き終えたところで、すぐに閉じる。
    fn open_input(
        &mut self,
        config: &InputConfig,
        listener: Listener,
        link: Arc<InputLink>,
    ) -> Box<dyn InputStream>;
}

/// 範囲で言われたサンプルレートから選ぶときの候補。
const STANDARD_RATES: [u32; 15] = [
    8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000,
    352_800, 384_000, 705_600, 768_000,
];

/// デバイスが言う範囲 (`ranges`: 両端を含む) を、選べるサンプルレートの並び (小さい順) にする。
/// 範囲の端、その中の標準的なレート、いまのレート `current` を並べる。エンジンが扱えないレートは入れない。
#[must_use]
pub fn selectable_rates(ranges: &[(u32, u32)], current: u32) -> Vec<u32> {
    let engine = aoto_core::MIN_SAMPLE_RATE_HZ..=aoto_core::MAX_SAMPLE_RATE_HZ;
    let supported = |rate: &u32| ranges.iter().any(|(min, max)| (*min..=*max).contains(rate));
    let mut rates: Vec<u32> = ranges
        .iter()
        .flat_map(|(min, max)| [*min, *max])
        .chain(STANDARD_RATES.into_iter().filter(supported))
        .chain(Some(current).filter(supported))
        .filter(|rate| engine.contains(rate))
        .collect();
    rates.sort_unstable();
    rates.dedup();
    rates
}

/// 本物のデバイス (cpal)。
pub struct Cpal {
    host: cpal::Host,
}

impl Default for Cpal {
    fn default() -> Self {
        Self {
            host: cpal::default_host(),
        }
    }
}

/// cpal のエラーの種類を、知らせの種類にする。音声デバイスのスレッドから呼ばれる: 確保しない。
#[must_use]
pub fn fault_of(kind: cpal::ErrorKind) -> Fault {
    use cpal::ErrorKind;
    match kind {
        ErrorKind::Xrun => Fault::Xrun,
        ErrorKind::DeviceNotAvailable => Fault::DeviceLost,
        ErrorKind::StreamInvalidated => Fault::ConfigChanged,
        ErrorKind::DeviceChanged => Fault::DefaultChanged,
        ErrorKind::PermissionDenied => Fault::PermissionDenied,
        _ => Fault::Other,
    }
}

/// cpal のエラーを、開けなかった理由にする。
fn open_error(error: &cpal::Error) -> OpenError {
    use cpal::ErrorKind;
    let failure = match error.kind() {
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => AudioFailure::DeviceLost,
        ErrorKind::UnsupportedConfig | ErrorKind::UnsupportedOperation => AudioFailure::Unsupported,
        ErrorKind::PermissionDenied => AudioFailure::PermissionDenied,
        _ => AudioFailure::OpenFailed,
    };
    OpenError::new(failure, error.to_string())
}

/// デバイスが言う形のうち、32-bit float で出せるもの: チャンネル数と、サンプルレートの範囲。無ければ `None`。
///
/// チャンネル数は、ここから読む (`default_output_config` からは読まない): 流れを何本も持つデバイス (機器セットなど) では、
/// `default_output_config` が言うのは最初の 1 本のチャンネル数だけで、デバイスの全部ではない。
fn output_layout(
    configs: impl Iterator<Item = cpal::SupportedStreamConfigRange>,
) -> Option<(u16, Vec<(u32, u32)>)> {
    let floats: Vec<_> = configs
        .filter(|range| range.sample_format() == cpal::SampleFormat::F32)
        .collect();
    let channels = floats
        .iter()
        .map(cpal::SupportedStreamConfigRange::channels)
        .max()
        .filter(|channels| *channels > 0)?;
    let ranges = floats
        .iter()
        .filter(|range| range.channels() == channels)
        .map(|range| (range.min_sample_rate(), range.max_sample_rate()))
        .collect();
    Some((channels, ranges))
}

impl Cpal {
    /// デバイス 1 つを、選べるものつきで書く。32-bit float で出せないデバイスは `None`。
    fn describe(device: &cpal::Device, default: Option<&cpal::DeviceId>) -> Option<AudioDevice> {
        use cpal::traits::DeviceTrait;
        let id = device.id().ok()?;
        let current = device.default_output_config().ok()?;
        let (channels, ranges) = output_layout(device.supported_output_configs().ok()?)?;
        let sample_rates = selectable_rates(&ranges, current.sample_rate());
        if sample_rates.is_empty() {
            return None;
        }
        let buffer_frames = match *current.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } => Some(BufferRange { min, max }),
            cpal::SupportedBufferSize::Unknown => None,
        };
        let name = device.description().map_or_else(
            |_| id.to_string(),
            |description| description.name().to_owned(),
        );
        Some(AudioDevice {
            is_default: default == Some(&id),
            id: id.to_string(),
            name,
            channels,
            sample_rate: current.sample_rate(),
            sample_rates,
            buffer_frames,
        })
    }
}

impl Backend for Cpal {
    fn devices(&mut self) -> Result<Vec<AudioDevice>, String> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let default = self
            .host
            .default_output_device()
            .and_then(|device| device.id().ok());
        let devices = self
            .host
            .output_devices()
            .map_err(|error| error.to_string())?;
        Ok(devices
            .filter_map(|device| Self::describe(&device, default.as_ref()))
            .collect())
    }

    fn default_output(&mut self) -> Option<String> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let device = self.host.default_output_device()?;
        device.id().ok().map(|id| id.to_string())
    }

    fn open(
        &mut self,
        config: &OpenConfig,
        mut renderer: Renderer,
        link: Arc<Link>,
    ) -> Result<Box<dyn Stream>, OpenError> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let gone = || OpenError::new(AudioFailure::DeviceLost, "the device is not there");
        let device = if config.as_default {
            // 既定の出力として開いた流れは、既定が替わったことを知らせてくる。
            let device = self.host.default_output_device().ok_or_else(gone)?;
            let id = device.id().map_err(|error| open_error(&error))?;
            if id.to_string() != config.device {
                return Err(gone());
            }
            device
        } else {
            let id: cpal::DeviceId = config.device.parse().map_err(|_| gone())?;
            self.host.device_by_id(&id).ok_or_else(gone)?
        };
        let stream_config = cpal::StreamConfig {
            channels: config.channels,
            sample_rate: config.sample_rate,
            buffer_size: config
                .buffer
                .map_or(cpal::BufferSize::Default, cpal::BufferSize::Fixed),
        };
        let host = Arc::new(HostClock::start());
        let stream = device
            .build_output_stream(
                stream_config,
                {
                    let host = Arc::clone(&host);
                    move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                        let timestamp = info.timestamp();
                        let moment = host.moment(timestamp.callback);
                        let speaker = nanos(timestamp.playback)
                            .map(Speaker::leaves_at)
                            .or_else(|| moment.map(|moment| Speaker::guessed_at(moment.now)));
                        renderer.fill(data, moment, speaker);
                    }
                },
                move |error: cpal::Error| link.faults.record(fault_of(error.kind())),
                None,
            )
            .map_err(|error| open_error(&error))?;
        host.set(stream.now());
        stream.play().map_err(|error| open_error(&error))?;
        Ok(Box::new(CpalStream { stream, device }))
    }

    fn input_devices(&mut self) -> Result<Vec<InputDevice>, String> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let default = self.host.default_input_device();
        let default = default.and_then(|device| device.id().ok());
        let devices = self.host.input_devices();
        let devices = devices.map_err(|error| error.to_string())?;
        Ok(devices
            .filter_map(|device| {
                let id = device.id().ok()?;
                let shape = input_shape(&device)?;
                let name = device.description().map_or_else(
                    |_| id.to_string(),
                    |description| description.name().to_owned(),
                );
                Some(InputDevice {
                    is_default: default.as_ref() == Some(&id),
                    id: id.to_string(),
                    name,
                    channels: shape.channels,
                    sample_rate: shape.sample_rate,
                })
            })
            .collect())
    }

    fn open_input(
        &mut self,
        config: &InputConfig,
        listener: Listener,
        link: Arc<InputLink>,
    ) -> Box<dyn InputStream> {
        let (handle, closed) = std::sync::mpsc::channel::<()>();
        let config = config.clone();
        let opening = Opening::new(Arc::clone(&link));
        // 開くのも閉じるのも、このスレッド: OS が許可を尋ねているあいだ、ここだけが待つ。
        let thread = std::thread::Builder::new()
            .name("aoto-input".to_owned())
            .spawn(move || keep_input_open(&config, listener, (&link, opening), &closed));
        if let Err(error) = thread {
            crate::report(format_args!("could not start the input thread: {error}"));
        }
        Box::new(CpalInput { _handle: handle })
    }
}

/// 入力デバイスの、いまの形。チャンネル数は、出力と同じ理由で、デバイスの全部 ([`output_layout`])。
fn input_shape(device: &cpal::Device) -> Option<Shape> {
    use cpal::traits::DeviceTrait;
    let config = device.default_input_config().ok()?;
    let (channels, _) = output_layout(device.supported_input_configs().ok()?)?;
    Some(Shape {
        sample_rate: config.sample_rate(),
        channels,
    })
}

/// 入力の形が変わっていないかを確かめる間隔。
const INPUT_CHECK: Duration = Duration::from_millis(100);

/// 入力を開いて、取っ手 (`closed` の相手) が捨てられるまで持っておく。
fn keep_input_open(
    config: &InputConfig,
    listener: Listener,
    (link, opening): (&Arc<InputLink>, Opening),
    closed: &std::sync::mpsc::Receiver<()>,
) {
    use std::sync::mpsc::RecvTimeoutError;
    let (_stream, device) = match open_input(config, listener, link) {
        Ok(opened) => {
            opening.settle(Ok(()));
            opened
        }
        Err(error) => return opening.settle(Err(error)),
    };
    let opened = Shape {
        sample_rate: config.sample_rate,
        channels: config.channels,
    };
    while closed.recv_timeout(INPUT_CHECK) == Err(RecvTimeoutError::Timeout) {
        // チャンネル数が変わったことは、デバイスの層からは届かない。
        if input_shape(&device).is_some_and(|shape| shape != opened) {
            link.faults.record(Fault::ConfigChanged);
        }
    }
}

fn open_input(
    config: &InputConfig,
    mut listener: Listener,
    link: &Arc<InputLink>,
) -> Result<(cpal::Stream, cpal::Device), OpenError> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let gone = || OpenError::new(AudioFailure::DeviceLost, "the device is not there");
    let id: cpal::DeviceId = config.device.parse().map_err(|_| gone())?;
    let device = cpal::default_host().device_by_id(&id).ok_or_else(gone)?;
    // 開く前に、一覧で見た形のままかを確かめる: 録るために、デバイスのレートを変えない。
    let shape = input_shape(&device).ok_or_else(gone)?;
    if (shape.sample_rate, shape.channels) != (config.sample_rate, config.channels) {
        return Err(OpenError::new(
            AudioFailure::Unsupported,
            "the device changed while it was being opened",
        ));
    }
    let stream_config = cpal::StreamConfig {
        channels: config.channels,
        sample_rate: config.sample_rate,
        buffer_size: cpal::BufferSize::Default,
    };
    let host = Arc::new(HostClock::start());
    let faults = Arc::clone(link);
    let stream = device
        .build_input_stream(
            stream_config,
            {
                let host = Arc::clone(&host);
                move |data: &[f32], info: &cpal::InputCallbackInfo| {
                    let at = nanos(info.timestamp().capture).map_or_else(
                        || Microphone::guessed_at(host.now()),
                        Microphone::reached_at,
                    );
                    listener.fill(data, at);
                }
            },
            move |error: cpal::Error| faults.faults.record(fault_of(error.kind())),
            None,
        )
        .map_err(|error| open_error(&error))?;
    host.set(stream.now());
    stream.play().map_err(|error| open_error(&error))?;
    Ok((stream, device))
}

/// 開いた入力の取っ手。捨てると、[`keep_input_open`] が閉じる。
struct CpalInput {
    _handle: std::sync::mpsc::Sender<()>,
}

impl InputStream for CpalInput {}

/// デバイスの層が言う時刻。言わなければ (0) `None`。
fn nanos(at: cpal::StreamInstant) -> Option<u64> {
    u64::try_from(at.as_nanos())
        .ok()
        .filter(|nanos| *nanos != 0)
}

/// ホストの時計 (MIDI の時刻と、コールバックの時刻の時計) の、いまを読むもの。
///
/// cpal は、いまの時刻を、流れの取っ手からしか答えない (コールバックの中では読めない)。だから、流れを作ったときに 1 度だけ
/// 読み、あとは [`Instant`] の経過を足す (macOS では、どちらも同じ時計で進む)。
struct HostClock {
    epoch: Instant,
    /// `epoch` のときの、ホストの時計 (ナノ秒)。まだ読んでいなければ 0。
    base: AtomicU64,
}

impl HostClock {
    fn start() -> Self {
        Self {
            epoch: Instant::now(),
            base: AtomicU64::new(0),
        }
    }

    fn elapsed(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    fn set(&self, now: cpal::StreamInstant) {
        let now = u64::try_from(now.as_nanos()).unwrap_or(0);
        self.base
            .store(now.saturating_sub(self.elapsed()), Ordering::Relaxed);
    }

    /// ホストの時計の、いま。
    fn now(&self) -> u64 {
        let base = self.base.load(Ordering::Relaxed);
        base.saturating_add(self.elapsed())
    }

    /// 頭が `output` に出るバッファを書くコールバックの、いま。
    fn moment(&self, output: cpal::StreamInstant) -> Option<Moment> {
        let base = self.base.load(Ordering::Relaxed);
        let output = nanos(output)?;
        (base != 0).then(|| Moment {
            output,
            now: self.now(),
        })
    }
}

/// cpal の流れと、そのデバイス。
struct CpalStream {
    stream: cpal::Stream,
    device: cpal::Device,
}

impl Stream for CpalStream {
    fn buffer_frames(&self) -> Option<u32> {
        use cpal::traits::StreamTrait;
        self.stream.buffer_size().ok()
    }

    fn device_shape(&self) -> Option<Shape> {
        use cpal::traits::DeviceTrait;
        let config = self.device.default_output_config().ok()?;
        let (channels, _) = output_layout(self.device.supported_output_configs().ok()?)?;
        Some(Shape {
            sample_rate: config.sample_rate(),
            channels,
        })
    }
}

/// テスト用のデバイスの層。決まったとおりに動き、音は出さない。
///
/// 流れのコールバックは、テストが [`Mock::pump`] で呼ぶ。デバイスを抜く・既定を替える・レートを外から変える・
/// 処理が間に合わなかったことにする、は、本物の層と同じ口 (`Faults::record`) で届く。
///
/// 本物の層 (cpal) に合わせてあること:
///
/// - **取っ手を捨てても、コールバックがすぐ壊されるとは限らない。** cpal は、既定の出力を見張るスレッドが流れの最後の
///   参照を持っていることがあり、そのあいだは、取っ手を捨てたあとも、コールバックが呼ばれ続け、コールバックの中身は、
///   あとでそのスレッドが壊す。[`Mock::linger`] で、そう振る舞う: 捨てられた流れは残り、[`Mock::pump_all`] が呼び続け、
///   [`Mock::release`] が (呼んだスレッドで) 壊す。コールバックは、流れごとの錠の中で動く (デバイスの層の錠とは別なので、
///   制御側が流れを止めている最中にも動ける)。
/// - **既定の出力として開いた流れには、デバイスのレートが外から変えられたことは届かない** (届くのは、既定が替わったことと、
///   デバイスがいなくなったこと)。固定して開いた流れには、届く。
#[cfg(test)]
pub mod mock {
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::thread::ThreadId;

    use super::{
        AudioDevice, AudioFailure, Backend, BufferRange, InputDevice, Microphone, OpenConfig,
        OpenError, Shape, Speaker, Stream,
    };
    use crate::audio::{Fault, Link, Renderer};
    use crate::audio_input::{InputConfig, InputLink, InputStream, Listener, Opening};
    use crate::live::Moment;

    /// コールバックの中身: データのコールバックが持つものと、エラーのコールバックが持つもの。
    struct Callbacks {
        renderer: Renderer,
        /// エラーのコールバックが持つ口 (持っているだけ。呼ぶのは、テスト: [`Slot::fault`])。
        _link: Arc<Link>,
    }

    /// 開いた流れ 1 つ。
    struct Slot {
        /// 何番めに開いた流れか (1 から)。
        number: usize,
        config: OpenConfig,
        /// テストが知らせを届ける口 (デバイスが、エラーのコールバックを呼ぶ)。コールバックが壊されたら、手放す。
        link: Mutex<Option<Arc<Link>>>,
        /// コールバックの中身。壊されたら `None`。コールバックは、この錠の中で動く。
        callbacks: Mutex<Option<Callbacks>>,
    }

    impl Slot {
        fn callbacks(&self) -> MutexGuard<'_, Option<Callbacks>> {
            self.callbacks.lock().expect("lock")
        }

        /// エラーのコールバックを呼ぶ。
        fn fault(&self, fault: Fault) {
            if let Some(link) = &*self.link.lock().expect("lock") {
                link.faults.record(fault);
            }
        }

        /// コールバックを壊す (呼んだスレッドで)。動いているコールバックが終わるのを待つ。`quietly` なら、壊すときに
        /// 確保も解放も起きないことを確かめる。
        fn destroy(&self, quietly: bool) {
            let callbacks = self.callbacks().take();
            if quietly {
                assert_no_alloc::assert_no_alloc(|| drop(callbacks));
            } else {
                drop(callbacks);
            }
            // テストの口は、デバイスの層のものではない: ここで手放す (最後の参照ではない。制御側が持っている)。
            let link = self.link.lock().expect("lock").take();
            drop(link);
        }

        /// コールバックを 1 度呼ぶ。中身は、確保も解放もしない。壊されていたら `None`。
        fn pump(
            &self,
            frames: usize,
            moment: Option<Moment>,
            speaker: Option<Speaker>,
        ) -> Option<Vec<f32>> {
            let mut callbacks = self.callbacks();
            let callbacks = callbacks.as_mut()?;
            let mut data = vec![1.0f32; frames * usize::from(self.config.channels)];
            assert_no_alloc::assert_no_alloc(|| {
                callbacks.renderer.fill(&mut data, moment, speaker);
            });
            Some(data)
        }
    }

    /// 開いた (か、許可を待っている) 入力 1 つ。
    struct InputSlot {
        config: InputConfig,
        link: Arc<InputLink>,
        listener: Mutex<Option<Listener>>,
    }

    /// OS が、マイクを使ってよいかを尋ねているか。
    #[derive(Default, PartialEq, Eq)]
    enum Permission {
        #[default]
        Granted,
        Asking,
    }

    #[derive(Default)]
    struct State {
        inputs: Vec<InputDevice>,
        input: Option<Arc<InputSlot>>,
        permission: Permission,
        /// 取っ手を捨てられたのに、まだ壊されていない入力 (許可を待っているあいだか、[`Mock::linger`])。
        abandoned: Vec<Arc<InputSlot>>,
        /// これまでに開こうとした入力の数と、前のものがあるのに開こうとした数 (0 のはず)。
        inputs_opened: usize,
        input_overlaps: usize,
        devices: Vec<AudioDevice>,
        running: Option<Arc<Slot>>,
        /// 取っ手を捨てられたのに、まだ壊されていない流れ ([`Mock::linger`])。
        lingering: Vec<Arc<Slot>>,
        /// 取っ手を捨てられても、コールバックを壊さずに残すか。
        linger: bool,
        /// これまでに開いた流れの数。
        opened: usize,
        /// これまでに閉じた (取っ手を捨てられた) 流れの番号と、閉じたスレッド。
        closed: Vec<(usize, ThreadId)>,
        /// 流れが動いているのに、もう 1 つ開こうとした回数 (0 のはず)。
        overlaps: usize,
        /// 次からの `open` を、この数だけ失敗させる。
        failing_opens: usize,
        /// そのときの理由 (決めていなければ、開けなかった)。
        failing_with: Option<AudioFailure>,
        /// `devices` を失敗させるか。
        listing_fails: bool,
        /// 開こうとした設定 (失敗したものも)。
        attempts: Vec<OpenConfig>,
        /// 一覧を調べた回数。
        listings: usize,
        /// 動いている流れのデバイスの、いまの形を読んだ回数。
        shape_reads: usize,
        /// 次の `open` の最中に、システムの既定の出力を、これに替える (開いた流れには、替わったことが届かない:
        /// 見張りを始める前に替わった)。
        default_during_open: Option<String>,
    }

    impl State {
        /// システムの既定の出力を `id` にする (知らせは届けない)。
        fn make_default(&mut self, id: &str) -> bool {
            if !self.devices.iter().any(|device| device.id == id) {
                return false;
            }
            for device in &mut self.devices {
                device.is_default = device.id == id;
            }
            true
        }
    }

    /// テスト用のデバイスの層。写し ([`Clone`]) は同じ中身を指すので、片方を制御側に渡し、もう片方でテストが動かす。
    #[derive(Clone, Default)]
    pub struct Mock {
        state: Arc<Mutex<State>>,
    }

    /// 44.1 / 48 / 96 kHz、64〜2048 フレーム、2 チャンネルのデバイス。いまのレートは 48 kHz。
    pub fn device(id: &str) -> AudioDevice {
        AudioDevice {
            id: id.to_owned(),
            name: id.to_uppercase(),
            is_default: false,
            channels: 2,
            sample_rate: 48_000,
            sample_rates: vec![44_100, 48_000, 96_000],
            buffer_frames: Some(BufferRange { min: 64, max: 2048 }),
        }
    }

    impl Mock {
        /// `devices` がつながっている状態。先頭が、システムの既定の出力。
        pub fn with(devices: Vec<AudioDevice>) -> Self {
            let mock = Self::default();
            {
                let mut state = mock.state();
                state.devices = devices;
                if let Some(first) = state.devices.first_mut() {
                    first.is_default = true;
                }
            }
            mock
        }

        fn state(&self) -> MutexGuard<'_, State> {
            self.state.lock().expect("lock")
        }

        /// デバイスをつなぐ。
        pub fn plug(&self, device: AudioDevice) {
            self.state().devices.push(device);
        }

        /// デバイスを抜く。その流れが動いていれば、いなくなったことが届く。既定だったら、残りの先頭が既定になる
        /// (既定についていく流れには、既定が替わったことではなく、いなくなったことが届く)。
        pub fn unplug(&self, id: &str) {
            let mut state = self.state();
            let was_default = state
                .devices
                .iter()
                .any(|device| device.id == id && device.is_default);
            state.devices.retain(|device| device.id != id);
            if was_default {
                if let Some(first) = state.devices.first_mut() {
                    first.is_default = true;
                }
            }
            if let Some(running) = &state.running {
                if running.config.device == id {
                    running.fault(Fault::DeviceLost);
                }
            }
        }

        /// システムの既定の出力を替える。動いている流れには、替わったことが届く (本物では、既定として開いた流れにだけ
        /// 届く。ここでは、どの流れにも届ける: 固定したデバイスの流れを替えないと決めるのは、制御側)。
        pub fn set_default(&self, id: &str) {
            let mut state = self.state();
            if !state.make_default(id) {
                return;
            }
            if let Some(running) = &state.running {
                if running.config.device != id {
                    running.fault(Fault::DefaultChanged);
                }
            }
        }

        /// 次の `open` の最中に、システムの既定の出力を `id` に替える (開いた流れには、替わったことが届かない)。
        pub fn set_default_during_the_next_open(&self, id: &str) {
            self.state().default_during_open = Some(id.to_owned());
        }

        /// デバイスのサンプルレートを、外から変える。固定して開いた流れが動いていれば、設定が無効になったことが届く。
        /// 既定の出力として開いた流れには、何も届かない (本物の層と同じ)。
        pub fn set_rate(&self, id: &str, sample_rate: u32) {
            let mut state = self.state();
            let mut changed = false;
            for device in &mut state.devices {
                // デバイスが受け付けないレートには、ならない。
                if device.id == id
                    && device.sample_rate != sample_rate
                    && device.sample_rates.contains(&sample_rate)
                {
                    device.sample_rate = sample_rate;
                    changed = true;
                }
            }
            if let Some(running) = &state.running {
                if changed && running.config.device == id && !running.config.as_default {
                    running.fault(Fault::ConfigChanged);
                }
            }
        }

        /// デバイスのチャンネル数を、外から変える (機器セットの組み替え)。どの流れにも、何も届かない (本物の層と同じ)。
        pub fn set_channels(&self, id: &str, channels: u16) {
            for device in &mut self.state().devices {
                if device.id == id {
                    device.channels = channels;
                }
            }
        }

        /// 動いている流れに、知らせを届ける (デバイスが、エラーのコールバックを呼ぶ)。
        pub fn fault(&self, fault: Fault) {
            if let Some(running) = &self.state().running {
                running.fault(fault);
            }
        }

        /// 動いている流れで、処理が間に合わなかったことにする。
        pub fn xrun(&self) {
            self.fault(Fault::Xrun);
        }

        /// 動いている流れの、エラーのコールバックが持っている口 (流れを止めたあとも、テストが持ち続けられる)。
        pub fn link(&self) -> Option<Arc<Link>> {
            let state = self.state();
            let running = state.running.as_ref()?;
            let link = running.link.lock().expect("lock");
            link.as_ref().map(Arc::clone)
        }

        /// 次からの `open` を、`count` 回失敗させる。
        pub fn fail_opens(&self, count: usize) {
            self.fail_opens_with(count, AudioFailure::OpenFailed);
        }

        /// 次からの `open` を、`count` 回、`failure` で失敗させる。
        pub fn fail_opens_with(&self, count: usize, failure: AudioFailure) {
            let mut state = self.state();
            state.failing_with = Some(failure);
            state.failing_opens = count;
        }

        /// デバイスの一覧を取れなくする・取れるようにする。
        pub fn fail_listing(&self, fails: bool) {
            self.state().listing_fails = fails;
        }

        /// 取っ手を捨てられても、コールバックを壊さずに残すか (本物の層で、見張りのスレッドが最後の参照を持っている
        /// あいだ)。残した流れは、[`pump_all`](Self::pump_all) が呼び続け、[`release`](Self::release) が壊す。
        pub fn linger(&self, linger: bool) {
            self.state().linger = linger;
        }

        /// 取っ手を捨てられたのに、まだ壊されていない流れの数。
        pub fn lingering(&self) -> usize {
            self.state().lingering.len()
        }

        fn slots(&self) -> Vec<Arc<Slot>> {
            let state = self.state();
            state
                .lingering
                .iter()
                .chain(&state.running)
                .map(Arc::clone)
                .collect()
        }

        /// 動いている流れのコールバックを 1 度呼ぶ (`frames` フレーム)。返すのは、書かれた音 (デバイスのチャンネル数で
        /// interleaved)。流れが動いていなければ `None`。コールバックの中身は、確保も解放もしない。
        pub fn pump(&self, frames: usize) -> Option<Vec<f32>> {
            let running = self.state().running.as_ref().map(Arc::clone)?;
            running.pump(frames, None, None)
        }

        /// [`pump`](Self::pump) と同じ。書いた音の頭は、`speaker` にスピーカーから出る。
        pub fn pump_out(&self, frames: usize, speaker: Speaker) -> Option<Vec<f32>> {
            let running = self.state().running.as_ref().map(Arc::clone)?;
            running.pump(frames, None, Some(speaker))
        }

        /// 入力デバイスをつなぐ。最初のものが、システムの既定の入力。
        pub fn plug_input(&self, id: &str, channels: u16, sample_rate: u32) {
            let mut state = self.state();
            let is_default = state.inputs.is_empty();
            state.inputs.push(InputDevice {
                id: id.to_owned(),
                name: id.to_uppercase(),
                is_default,
                channels,
                sample_rate,
            });
        }

        /// 入力デバイスを抜く。使っていれば、いなくなったことが届き、もう何も届かない。
        pub fn unplug_input(&self, id: &str) {
            let mut state = self.state();
            state.inputs.retain(|device| device.id != id);
            if let Some(input) = &state.input {
                if input.config.device == id {
                    input.link.faults.record(Fault::DeviceLost);
                }
            }
        }

        /// 使っている入力に、知らせを届ける。
        pub fn input_fault(&self, fault: Fault) {
            if let Some(input) = &self.state().input {
                input.link.faults.record(fault);
            }
        }

        /// 使っている入力のコールバックだけを壊す。開けたかどうかは、まだ言わない (開くスレッドが、このあとで言う)。
        pub fn drop_the_listener(&self) {
            let input = self.state().input.as_ref().map(Arc::clone);
            input.expect("input").listener.lock().expect("lock").take();
        }

        /// 次から、OS が、マイクを使ってよいかを尋ねる: [`answer`](Self::answer) まで、何も届かない。
        pub fn ask_for_permission(&self) {
            self.state().permission = Permission::Asking;
        }

        /// 尋ねられたことに答える。待っているあいだに取っ手を捨てられた入力は、ここで片づく。
        pub fn answer(&self, allowed: bool) {
            let abandoned = {
                let mut state = self.state();
                state.permission = Permission::Granted;
                if let Some(input) = state.input.as_ref().filter(|_| !allowed) {
                    let denied = AudioFailure::PermissionDenied;
                    let link = Arc::clone(&input.link);
                    Opening::new(link).settle(Err(OpenError::new(denied, "the mock said no")));
                }
                std::mem::take(&mut state.abandoned)
            };
            for slot in abandoned {
                slot.listener.lock().expect("lock").take();
            }
        }

        /// 入力のコールバックを 1 度呼ぶ。`data` は、デバイスのチャンネル数で interleaved。確保も解放もしないことを確かめる。
        /// 開いていなければ (許可を待っているあいだも)、何もせずに `false`。
        pub fn hear(&self, data: &[f32], at: Microphone) -> bool {
            let input = {
                let state = self.state();
                let input = state.input.as_ref().map(Arc::clone);
                input.filter(|_| state.permission == Permission::Granted)
            };
            let Some(input) = input else {
                return false;
            };
            let mut listener = input.listener.lock().expect("lock");
            let Some(listener) = listener.as_mut() else {
                return false;
            };
            assert_no_alloc::assert_no_alloc(|| listener.fill(data, at));
            true
        }

        /// 使っている入力。
        pub fn input(&self) -> Option<InputConfig> {
            self.state()
                .input
                .as_ref()
                .map(|input| input.config.clone())
        }

        /// 開こうとした入力の数と、前のものがあるのに開こうとした数。
        pub fn inputs_opened(&self) -> (usize, usize) {
            let state = self.state();
            (state.inputs_opened, state.input_overlaps)
        }

        /// [`pump`](Self::pump) と同じ。コールバックは、`moment` に起きる。
        pub fn pump_at(&self, frames: usize, moment: Moment) -> Option<Vec<f32>> {
            let running = self.state().running.as_ref().map(Arc::clone)?;
            running.pump(frames, Some(moment), None)
        }

        /// まだ壊されていない流れすべて (取っ手を捨てられたものも) のコールバックを、開いた順に 1 度ずつ呼ぶ。
        /// 返すのは、流れの番号と、書かれた音。
        pub fn pump_all(&self, frames: usize) -> Vec<(usize, Vec<f32>)> {
            self.slots()
                .iter()
                .filter_map(|slot| Some((slot.number, slot.pump(frames, None, None)?)))
                .collect()
        }

        /// 取っ手を捨てられた流れのコールバックを、ここ (呼んだスレッド) で壊す。壊すときに、確保も解放も起きない
        /// こと (コールバックが持っていたものは、制御側が引き取っている) を確かめる。返すのは、壊した数。
        pub fn release(&self) -> usize {
            let (lingering, inputs) = {
                let mut state = self.state();
                (
                    std::mem::take(&mut state.lingering),
                    std::mem::take(&mut state.abandoned),
                )
            };
            for slot in &lingering {
                slot.destroy(true);
            }
            for slot in inputs {
                let listener = slot.listener.lock().expect("lock").take();
                assert_no_alloc::assert_no_alloc(|| drop(listener));
            }
            lingering.len()
        }

        /// 動いている流れが、次のコールバックで鳴らす計画。
        pub fn latest(&self) -> Option<aoto_engine::plan::RenderPlan> {
            let running = self.state().running.as_ref().map(Arc::clone)?;
            let mut callbacks = running.callbacks();
            callbacks.as_mut()?.renderer.latest().cloned()
        }

        /// 動いている流れのエンジンが、まだ録るつもりでいるか。
        pub fn is_recording(&self) -> bool {
            let running = self.state().running.as_ref().map(Arc::clone);
            running.is_some_and(|running| {
                let callbacks = running.callbacks();
                callbacks
                    .as_ref()
                    .is_some_and(|it| it.renderer.is_recording())
            })
        }

        /// 動いている流れの設定。
        pub fn running(&self) -> Option<OpenConfig> {
            self.state()
                .running
                .as_ref()
                .map(|running| running.config.clone())
        }

        /// いまの一覧 (テストが、状態と突き合わせる)。
        pub fn listed(&self) -> Vec<AudioDevice> {
            self.state().devices.clone()
        }

        /// これまでに開いた流れの数。
        pub fn opened(&self) -> usize {
            self.state().opened
        }

        /// これまでに閉じた流れの番号と、閉じたスレッド。
        pub fn closed(&self) -> Vec<(usize, ThreadId)> {
            self.state().closed.clone()
        }

        /// 流れが動いているのに、もう 1 つ開こうとした回数。
        pub fn overlaps(&self) -> usize {
            self.state().overlaps
        }

        /// 開こうとした設定 (失敗したものも)。
        pub fn attempts(&self) -> Vec<OpenConfig> {
            self.state().attempts.clone()
        }

        /// 一覧を調べた回数 (開き直しは、1 度につき 1 回調べる)。
        pub fn listings(&self) -> usize {
            self.state().listings
        }

        /// 動いている流れのデバイスの、いまの形を読んだ回数 (刻みごとに 1 回)。
        pub fn shape_reads(&self) -> usize {
            self.state().shape_reads
        }
    }

    /// 開いた流れの取っ手。捨てると、その流れが止まる ([`Mock::linger`] のあいだは、止まるのが遅れる)。
    struct Handle {
        state: Arc<Mutex<State>>,
        number: usize,
        device: String,
        buffer: Option<u32>,
    }

    impl Stream for Handle {
        fn buffer_frames(&self) -> Option<u32> {
            self.buffer
        }

        fn device_shape(&self) -> Option<Shape> {
            let mut state = self.state.lock().expect("lock");
            state.shape_reads += 1;
            let device = state.devices.iter().find(|device| device.id == self.device);
            device.map(|device| Shape {
                sample_rate: device.sample_rate,
                channels: device.channels,
            })
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            let stopped = {
                let mut state = self.state.lock().expect("lock");
                let running = state
                    .running
                    .take_if(|running| running.number == self.number);
                state
                    .closed
                    .push((self.number, std::thread::current().id()));
                match running {
                    Some(running) if state.linger => {
                        state.lingering.push(running);
                        None
                    }
                    running => running,
                }
            };
            // コールバックの中身は、動いているコールバックが終わるのを待って、流れを捨てたスレッドで壊す。
            if let Some(slot) = stopped {
                slot.destroy(false);
            }
        }
    }

    /// 開いた入力の取っ手。捨てると、入力が閉じる。許可を待っているあいだは、答えが出るまで閉じきらない (本物と同じ)。
    struct InputHandle(Arc<Mutex<State>>);

    impl InputStream for InputHandle {}

    impl Drop for InputHandle {
        fn drop(&mut self) {
            let closed = {
                let mut state = self.0.lock().expect("lock");
                let input = state.input.take();
                if state.permission == Permission::Asking || state.linger {
                    state.abandoned.extend(input);
                    return;
                }
                input
            };
            // 壊すときも、確保も解放もしない: 残りは、制御側が持っている。
            if let Some(slot) = closed {
                let listener = slot.listener.lock().expect("lock").take();
                assert_no_alloc::assert_no_alloc(|| drop(listener));
            }
        }
    }

    impl Backend for Mock {
        fn input_devices(&mut self) -> Result<Vec<InputDevice>, String> {
            Ok(self.state().inputs.clone())
        }

        fn open_input(
            &mut self,
            config: &InputConfig,
            listener: Listener,
            link: Arc<InputLink>,
        ) -> Box<dyn InputStream> {
            let mut state = self.state();
            state.inputs_opened += 1;
            if state.input.is_some() || !state.abandoned.is_empty() {
                state.input_overlaps += 1;
            }
            state.input = Some(Arc::new(InputSlot {
                config: config.clone(),
                link,
                listener: Mutex::new(Some(listener)),
            }));
            Box::new(InputHandle(Arc::clone(&self.state)))
        }

        fn devices(&mut self) -> Result<Vec<AudioDevice>, String> {
            let mut state = self.state();
            state.listings += 1;
            if state.listing_fails {
                return Err("the mock cannot list devices".to_owned());
            }
            Ok(state.devices.clone())
        }

        fn default_output(&mut self) -> Option<String> {
            let state = self.state();
            let default = state.devices.iter().find(|device| device.is_default);
            default.map(|device| device.id.clone())
        }

        fn open(
            &mut self,
            config: &OpenConfig,
            renderer: Renderer,
            link: Arc<Link>,
        ) -> Result<Box<dyn Stream>, OpenError> {
            let mut state = self.state();
            state.attempts.push(config.clone());
            if state.running.is_some() {
                state.overlaps += 1;
            }
            if state.failing_opens > 0 {
                state.failing_opens -= 1;
                let failure = state.failing_with.unwrap_or(AudioFailure::OpenFailed);
                return Err(OpenError::new(failure, "the mock is busy"));
            }
            let Some(device) = state
                .devices
                .iter_mut()
                .find(|device| device.id == config.device)
            else {
                return Err(OpenError::new(AudioFailure::DeviceLost, "no such device"));
            };
            if config.as_default && !device.is_default {
                return Err(OpenError::new(AudioFailure::DeviceLost, "not the default"));
            }
            let buffer_fits = config.buffer.is_none_or(|frames| {
                device
                    .buffer_frames
                    .is_some_and(|range| (range.min..=range.max).contains(&frames))
            });
            if !device.sample_rates.contains(&config.sample_rate)
                || config.channels != device.channels
                || !buffer_fits
            {
                return Err(OpenError::new(AudioFailure::Unsupported, "unsupported"));
            }
            // 開くと、デバイスのレートが替わる (本物と同じ。自分の流れには、無効になった知らせは来ない)。
            device.sample_rate = config.sample_rate;
            if let Some(id) = state.default_during_open.take() {
                state.make_default(&id);
            }
            state.opened += 1;
            let number = state.opened;
            state.running = Some(Arc::new(Slot {
                number,
                config: config.clone(),
                link: Mutex::new(Some(Arc::clone(&link))),
                callbacks: Mutex::new(Some(Callbacks {
                    renderer,
                    _link: link,
                })),
            }));
            Ok(Box::new(Handle {
                state: Arc::clone(&self.state),
                number,
                device: config.device.clone(),
                buffer: config.buffer.or(Some(512)),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use cpal::{SampleFormat, SupportedBufferSize, SupportedStreamConfigRange};

    use super::output_layout;

    /// 機器セットのように流れを何本も持つデバイスでも、チャンネル数は、デバイスの全部 (`supported_output_configs` が言う数)。
    #[test]
    fn the_channel_count_is_that_of_the_whole_device_and_only_float_formats_count() {
        let range = |channels, min, max, format| {
            SupportedStreamConfigRange::new(
                channels,
                min,
                max,
                SupportedBufferSize::Unknown,
                format,
            )
        };
        let float = SampleFormat::F32;
        let layout = |ranges: Vec<_>| output_layout(ranges.into_iter());
        assert_eq!(
            layout(vec![
                range(8, 44_100, 44_100, float),
                range(8, 48_000, 96_000, float)
            ]),
            Some((8, vec![(44_100, 44_100), (48_000, 96_000)]))
        );
        // いちばん多いチャンネル数で開けるレートだけを並べる。
        assert_eq!(
            layout(vec![
                range(2, 192_000, 192_000, float),
                range(6, 48_000, 48_000, float),
                range(16, 48_000, 48_000, SampleFormat::I16),
            ]),
            Some((6, vec![(48_000, 48_000)]))
        );
        assert_eq!(
            layout(vec![range(2, 48_000, 48_000, SampleFormat::I16)]),
            None
        );
        assert_eq!(layout(vec![range(0, 48_000, 48_000, float)]), None);
        assert_eq!(layout(Vec::new()), None);
    }
}
