//! テスト用のデバイスの層。決まったとおりに動き、音は出さない。
//!
//! 流れのコールバックは、テストが [`Mock::pump`] で呼ぶ。デバイスを抜く・既定を替える・レートを外から変える・
//! 処理が間に合わなかったことにする、は、本物の層と同じ口 (`Faults::record`) で届く。
//!
//! 本物の層 (cpal) に合わせてあること:
//!
//! - **取っ手を捨てても、コールバックがすぐ壊されるとは限らない。** cpal は、既定の出力を見張るスレッドが流れの最後の
//!   参照を持っていることがあり、そのあいだは、取っ手を捨てたあとも、コールバックが呼ばれ続け、コールバックの中身は、
//!   あとでそのスレッドが壊す。[`Mock::linger`] で、そう振る舞う: 捨てられた流れは残り、[`Mock::pump_all`] が呼び続け、
//!   [`Mock::release`] が (呼んだスレッドで) 壊す。コールバックは、流れごとの錠の中で動く (デバイスの層の錠とは別なので、
//!   制御側が流れを止めている最中にも動ける)。
//! - **既定の出力として開いた流れには、デバイスのレートが外から変えられたことは届かない** (届くのは、既定が替わったことと、
//!   デバイスがいなくなったこと)。固定して開いた流れには、届く。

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
