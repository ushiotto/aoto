//! ドラムのパッドの出口: どのチェーンを名指しできて、どのチェーンに入るか。
//!
//! 入るかどうかは、決まりを読まずに、音で答える: そのパッドだけを鳴らし、ラックのほかのチェーンをミュートして、エンジンの出したものを聞く。

use aoto_core::{
    AssetSource, Command, DeviceKind, Generation, Host, HostRef, Identity, PadId, RackChainId,
    RackId, SampleRate, Session, TrackId, TrackRef,
};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;
use aoto_pcm::{Loader, Pcm, Shelf, SoundKey};
use serde_json::json;

use super::{lines, refusal, run, shown, Row};

const RATE: u32 = 48_000;
/// 音の長さと、聞く長さ。
const FRAMES: usize = 2_400;
const PADS: u8 = 3;

/// パッドの鳴らす音。
fn sound() -> Pcm {
    let rate = SampleRate::new(RATE).expect("a rate");
    let mut loader = Loader::new(FRAMES as u64, 1, rate).expect("memory");
    let wave = |at: usize| 0.5 * (std::f64::consts::TAU * 0.01 * at as f64).sin();
    loader.push(&(0..FRAMES).map(wave).collect::<Vec<_>>());
    loader.finish().expect("a sound")
}

fn content() -> Identity {
    Identity::from_digest(1 << 20, [1; 32])
}

/// 表の舞台を作る手。
struct Kits(Session);

impl Kits {
    fn run(&mut self, command: Command) {
        run(&mut self.0, command);
    }

    /// パッドが 3 枚のドラムと、そのすぐうしろの、チェーンが `chains` 本のラック。
    fn kit(&mut self, name: &str, chains: usize, named: &[(usize, usize)]) -> TrackId {
        let name = name.to_owned();
        self.run(Command::TrackAdd { name });
        let track = self.0.project().tracks.last().expect("a track");
        let (id, extra) = (track.id, track.devices.len() - 1);
        for _ in 0..extra {
            let (track, device) = (host(id), 2.into());
            self.run(Command::DeviceRemove { track, device });
        }
        for pad in 0..PADS {
            self.run(Command::PadAdd {
                track: id.into(),
                note: 36 + pad,
                asset: Some(1.into()),
                low: None,
                high: None,
                name: None,
            });
        }
        self.rack(id, chains);
        self.name(id, named);
        id
    }

    /// 音源のすぐうしろに、`chains` 本のラックを足す。
    fn rack(&mut self, id: TrackId, chains: usize) {
        self.front(id);
        let (first, last) = (2.into(), 2.into());
        let track = host(id);
        self.run(Command::RackGroup { track, first, last });
        // 足したチェーンは、はじめはミュート。前のラックで消えた音は、うしろのラックに届かない。
        for chain in 2..=chains {
            self.run(Command::RackChainAdd {
                track: host(id),
                rack: 1.into(),
                name: None,
            });
            self.run(Command::RackChainSetMute {
                track: host(id),
                rack: 1.into(),
                chain: chain.into(),
                muted: false,
            });
        }
    }

    /// 音源のすぐうしろに、デバイスを足す。
    fn front(&mut self, id: TrackId) {
        self.run(Command::DeviceInsert {
            track: host(id),
            position: 2,
            kind: DeviceKind::Gain,
            chain: None,
        });
    }

    /// パッドに、チェーンを名指しさせる (どちらも番号)。
    fn name(&mut self, id: TrackId, named: &[(usize, usize)]) {
        for (pad, chain) in named {
            self.run(Command::PadSetChain {
                track: id.into(),
                pad: (*pad).into(),
                chain: Some((*chain).into()),
            });
        }
    }
}

fn host(id: TrackId) -> HostRef {
    Host::Track(TrackRef::from(id))
}

fn stage() -> Session {
    let mut kits = Kits(Session::default());
    let source = AssetSource {
        name: "hit.wav".to_owned(),
        content: content(),
        channels: 1,
        sample_rate: RATE,
        frames: FRAMES as u64,
    };
    kits.run(Command::AssetAdd {
        source: Box::new(source),
    });
    kits.run(Command::SceneAdd {
        name: "A".to_owned(),
    });
    kits.kit("Nobody", 3, &[]);
    kits.kit("First", 3, &[(1, 1)]);
    kits.kit("Second", 3, &[(1, 2)]);
    kits.kit("Both", 3, &[(1, 1), (2, 2)]);
    kits.kit("Two", 3, &[(1, 2), (3, 2)]);
    kits.kit("Alone", 1, &[]);
    kits.kit("Alone and named", 1, &[(1, 1)]);
    // ラックの前に何かあれば、名指しは休む。
    let resting = kits.kit("Resting", 2, &[(1, 2)]);
    kits.front(resting);
    // 休んでいる名指しと、効いている名指し。
    let moved = kits.kit("Moved", 2, &[(1, 2)]);
    kits.rack(moved, 2);
    kits.name(moved, &[(2, 2)]);
    // 見るのは位置だけ。
    let bypassed = kits.kit("Bypassed", 2, &[(1, 2)]);
    kits.run(Command::DeviceSetBypass {
        track: host(bypassed),
        device: 2.into(),
        bypassed: true,
    });
    // ラックまるごとなら、名指しは残り、どのチェーンをミュートしても、どのパッドも鳴る。
    let passed = kits.kit("Passed", 2, &[(1, 1), (2, 2)]);
    kits.run(Command::RackSetBypass {
        track: host(passed),
        rack: 1.into(),
        bypassed: true,
    });
    kits.0
}

/// `track` のチェーンと、そのラック。
fn chains(session: &Session, track: TrackId) -> Vec<(RackId, RackChainId)> {
    let mut own = session.project().tracks.iter();
    let own = own.find(|own| own.id == track).expect("the track");
    let racks = own.racks.iter();
    racks
        .flat_map(|rack| rack.chains.iter().map(|chain| (rack.id, chain.id)))
        .collect()
}

/// パッド (高さ `note`) だけを、`chain` のほかのチェーンをミュートして鳴らすと、音が出るか。
fn is_heard(
    stage: &Session,
    shelf: &Shelf,
    track: TrackId,
    note: u8,
    (rack, chain): (RackId, RackChainId),
) -> bool {
    let mut session = stage.clone();
    for (_, other) in chains(stage, track).iter().filter(|own| own.0 == rack) {
        run(
            &mut session,
            Command::RackChainSetMute {
                track: host(track),
                rack: rack.into(),
                chain: (*other).into(),
                muted: *other != chain,
            },
        );
    }
    let (track, scene) = (TrackRef::from(track), 1);
    let name = "Hit".to_owned();
    for command in [
        Command::ClipSet {
            track,
            scene: scene.into(),
            name,
        },
        Command::NoteAdd {
            track,
            scene: scene.into(),
            pitch: note,
            start: 0.0,
            length: 0.5,
            velocity: 127,
        },
        Command::ClipLaunch {
            track,
            scene: scene.into(),
        },
    ] {
        run(&mut session, command);
    }
    let project = session.project();
    let sounds = project.assets.iter().map(|own| SoundKey::from(&own.source));
    let sounds = shelf.lend(sounds);
    let plan =
        RenderPlan::with_samples(Generation::FIRST, project, session.runtime(), &sounds, RATE);
    let mut out = vec![0.0_f32; FRAMES * 2];
    Engine::new(RATE).render(&plan, &mut out);
    let peak = out.iter().fold(0.0_f32, |most, own| most.max(own.abs()));
    assert!(
        peak == 0.0 || peak > 0.01,
        "neither heard nor silent: {peak}"
    );
    peak > 0.0
}

/// 名指しできるか。
fn names(session: &Session) -> Vec<Row> {
    let mut rows = Vec::new();
    for own in &session.project().tracks {
        for (_, chain) in chains(session, own.id) {
            let pad: PadId = own.pads[0].id;
            let refused = refusal(
                session,
                &Command::PadSetChain {
                    track: own.id.into(),
                    pad: pad.into(),
                    chain: Some(chain.into()),
                },
            );
            rows.push(Row {
                rule: "name",
                told: json!({"track": own.id, "pad": pad, "chain": chain, "refused": refused}),
                refused,
            });
        }
    }
    rows
}

/// 入るか。
fn sounds(session: &Session) -> Vec<Row> {
    let mut shelf = Shelf::new(1 << 24);
    let pcm = sound();
    let room = shelf.reserve(pcm.bytes()).expect("room");
    shelf.insert(room, content(), pcm).expect("its room");
    let mut rows = Vec::new();
    for own in &session.project().tracks {
        for place in chains(session, own.id) {
            for pad in &own.pads {
                let heard = is_heard(session, &shelf, own.id, pad.note, place);
                rows.push(Row {
                    rule: "hear",
                    refused: (!heard).then(|| "Silent".to_owned()),
                    told: json!({"track": own.id, "chain": place.1, "pad": pad.id, "heard": heard}),
                });
            }
        }
    }
    rows
}

pub fn table() -> (&'static str, String, Vec<Row>) {
    let session = stage();
    let (mut names, sounds) = (names(&session), sounds(&session));
    let text = format!(
        "import type {{ PadId, Project, RackChainId, TrackId }} from \"../../types\";\n\n\
         export const PROJECT: Project = {};\n\n\
         /** パッドに、そのチェーンを名指しさせられるか。 */\n\
         export const PAD_NAMES: readonly {{\n  track: TrackId;\n  pad: PadId;\n  chain: RackChainId;\n  refused: string | null;\n}}[] = [\n{}];\n\n\
         /** パッドの音が、そのチェーンに入るか (エンジンの出した音)。 */\n\
         export const PAD_SOUNDS: readonly {{ track: TrackId; chain: RackChainId; pad: PadId; heard: boolean }}[] = [\n{}];\n",
        shown(&session),
        lines(&names),
        lines(&sounds),
    );
    names.extend(sounds);
    ("padChains.ts", text, names)
}
