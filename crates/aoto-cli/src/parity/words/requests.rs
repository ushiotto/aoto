//! 長い依頼の、CLI での書き方。

use super::*;

/// バウンスの行 (`aoto` のあと)。
pub(crate) fn bounce_words(order: &BounceOrder) -> Vec<String> {
    let mut line = vec!["bounce".to_owned(), order.track.to_string()];
    match &order.what {
        BounceWhat::Song => line.push("--song".to_owned()),
        BounceWhat::Clip {
            scene,
            turns,
            settled,
        } => {
            line.extend([scene.to_string(), format!("--turns={turns}")]);
            line.extend(settled.then(|| "--settled".to_owned()));
        }
    }
    line.extend(order.replace.then(|| "--replace".to_owned()));
    let rate = order.sample_rate.map(|hz| format!("--sample-rate={hz}"));
    line.extend(rate);
    line
}

/// クリップを切る行 (`aoto` のあと)。
pub(crate) fn slice_by_words(by: &SliceBy) -> Vec<String> {
    match by {
        SliceBy::Hits => Vec::new(),
        SliceBy::Grid { beats } => vec![format!("--grid={beats}")],
        SliceBy::At { frames } => frames.iter().map(|at| format!("--at={at}")).collect(),
    }
}

pub(crate) fn slice_words(order: &SliceOrder) -> Vec<String> {
    let mut line = vec![
        "clip-slice".to_owned(),
        order.track.to_string(),
        order.scene.to_string(),
    ];
    line.extend(slice_by_words(&order.by));
    line.extend(order.dry_run.then(|| "--dry-run".to_owned()));
    line
}

/// 音から表を切る行 (`aoto` のあと)。
pub(crate) fn table_cut_words(order: &TableCutOrder) -> Vec<String> {
    let mut line = vec!["table-cut".to_owned(), order.track.to_string()];
    match &order.source {
        TableSource::Asset { asset } => line.push(format!("--asset={asset}")),
        TableSource::File { path, seen } => {
            line.push(format!("--file={}", path.to_string_lossy()));
            line.extend(seen.as_ref().map(|seen| format!("--seen={}", seen.0)));
        }
    }
    line.extend(match order.cycle {
        TableCycle::Pitch => None,
        TableCycle::Frames { frames } => Some(format!("--cycle={frames}")),
        TableCycle::Note { note } => Some(format!("--note={note}")),
    });
    line.push(format!("--waves={}", order.waves));
    line.extend(order.start.map(|frame| format!("--start={frame}")));
    line.extend(order.end.map(|frame| format!("--end={frame}")));
    line.push(format!("--fade={}", order.fade));
    line.extend(order.dry_run.then(|| "--dry-run".to_owned()));
    line.extend(order.outline.then(|| "--outline".to_owned()));
    line
}

pub(crate) fn midi_export_words(order: &MidiExportOrder) -> Vec<String> {
    let mut line = words(&["midi-export", &order.out.to_string_lossy()]);
    match &order.what {
        MidiWhat::Clip { track, scene } => line.extend([track.to_string(), scene.to_string()]),
        MidiWhat::Song => line.push("--song".to_owned()),
    }
    line
}

pub(crate) fn several_words(order: &SeveralOrder) -> Vec<String> {
    let mut line = vec!["assets-import".to_owned()];
    match order.into {
        Some(Spread::Slots { track, scene }) => {
            line.extend([format!("--track={track}"), format!("--scene={scene}")]);
        }
        Some(Spread::Pads { track, note }) => {
            line.extend([format!("--drums={track}"), format!("--note={note}")]);
        }
        None => {}
    }
    let files = order.files.iter();
    line.extend(files.map(|path| path.to_string_lossy().into_owned()));
    line
}

pub(crate) fn midi_words(order: &MidiOrder) -> Vec<String> {
    let mut line = vec![
        "midi-import".to_owned(),
        order.path.to_string_lossy().into_owned(),
        order.track.to_string(),
        order.scene.to_string(),
        format!("--from={}", order.from),
    ];
    line.extend(order.channel.map(|own| format!("--channel={own}")));
    line.extend(order.tempos_at.map(|own| format!("--tempos-at={own}")));
    line
}

/// 書き出しの行 (`aoto` のあと)。
pub(crate) fn export_words(order: &ExportOrder) -> Vec<String> {
    let mut rest = words(&["render", &order.out.to_string_lossy()]);
    match &order.what {
        ExportWhat::Playing { bars } => rest.push(format!("--bars={bars}")),
        ExportWhat::Launched { scene, clips, bars } => {
            rest.push(format!("--bars={bars}"));
            rest.extend(scene.map(|scene| format!("--scene={scene}")));
            for clip in clips {
                let (track, scene) = (clip.track.to_string(), clip.scene.to_string());
                rest.extend(["--clip".to_owned(), track, scene]);
            }
        }
        ExportWhat::Song { from, to } => {
            rest.push("--song".to_owned());
            rest.extend(from.map(|from| format!("--from={from}")));
            rest.extend(to.map(|to| format!("--to={to}")));
        }
    }
    match order.tail {
        tail if tail.is_none() => {}
        ExportTail::Seconds { seconds } => rest.push(format!("--tail={seconds}")),
        ExportTail::Silent { limit } => {
            rest.extend(["--tail=silent".to_owned(), format!("--tail-limit={limit}")]);
        }
    }
    rest.extend(order.seed.map(|seed| format!("--seed={seed}")));
    rest.extend(order.click.then(|| "--click".to_owned()));
    rest.push(format!("--sample-rate={}", order.sample_rate));
    let format = match order.format {
        ExportFormat::F32 => "f32",
        ExportFormat::I24 => "i24",
        ExportFormat::I16 => "i16",
    };
    rest.push(format!("--format={format}"));
    rest.extend(order.stems.then(|| "--stems".to_owned()));
    let normalize = order.normalize.map(|peak| format!("--normalize={peak}"));
    rest.extend(normalize);
    rest.extend(order.lufs.map(|own| format!("--lufs={own}")));
    rest.extend(order.true_peak.map(|own| format!("--true-peak={own}")));
    rest.extend(order.dither.then(|| "--dither".to_owned()));
    rest
}

pub(crate) fn midi_set_words(inputs: &MidiInputs) -> Vec<String> {
    let words = match inputs {
        MidiInputs::All => vec!["all".to_owned()],
        MidiInputs::Only(ids) if ids.is_empty() => vec!["none".to_owned()],
        MidiInputs::Only(ids) => ids.clone(),
    };
    line("midi-set", words)
}

pub(crate) fn clip_hear_words(
    slot: [String; 2],
    (start, end): (u64, u64),
    over: bool,
) -> Vec<String> {
    let stretch = [format!("--start={start}"), format!("--end={end}")];
    let over = over.then(|| "--over".to_owned());
    line("clip-hear", slot.into_iter().chain(stretch).chain(over))
}

pub(crate) fn midi_learn_words(target: Option<&impl ToString>, only: Option<u32>) -> Vec<String> {
    let target = target.map_or_else(|| "off".to_owned(), ToString::to_string);
    let only = named([("--only", only.map(|number| number.to_string()))]);
    line("midi-learn", std::iter::once(target).chain(only))
}

pub(crate) fn audio_set_words(change: &AudioChange) -> Vec<String> {
    let AudioChange {
        device,
        sample_rate,
        buffer,
        pair,
        input,
    } = change;
    let flags = named([
        ("--device", device.as_ref().map(s)),
        ("--sample-rate", sample_rate.as_ref().map(s)),
        ("--buffer", buffer.as_ref().map(s)),
        ("--channels", pair.as_ref().map(s)),
        ("--input", input.device.as_ref().map(s)),
        ("--input-channels", input.channels.as_ref().map(s)),
        ("--record-offset", input.offset_frames.as_ref().map(s)),
    ]);
    line("audio-set", flags)
}

pub(crate) fn save_words(path: Option<&Path>, overwrite: Option<&FileIdentity>) -> Vec<String> {
    let path = path.map(|path| path.to_string_lossy().into_owned());
    line(
        "save",
        named([("--overwrite", overwrite.map(s))]).chain(path),
    )
}

pub(crate) fn asset_import_words(
    path: &Path,
    into: Option<&ImportTarget>,
    seen: Option<&SoundSeen>,
) -> Vec<String> {
    let path = path.to_string_lossy();
    let mut line = match into {
        Some(ImportTarget::Sliced { scene, .. }) => {
            words(&["sound-slice", &path, &scene.to_string()])
        }
        _ => words(&["asset-import", &path]),
    };
    line.extend(match into {
        Some(ImportTarget::Sliced { by, .. }) => slice_by_words(by),
        None => Vec::new(),
        Some(ImportTarget::Slot { track, scene }) => {
            vec![format!("--track={track}"), format!("--scene={scene}")]
        }
        Some(ImportTarget::Sampler { track }) => vec![format!("--sampler={track}")],
        Some(ImportTarget::Table { track }) => vec![format!("--table={track}")],
        Some(ImportTarget::NewAudioTrack { scene }) => {
            vec!["--new-track".to_owned(), format!("--scene={scene}")]
        }
        Some(ImportTarget::Pad { track, pad }) => {
            vec![format!("--drums={track}"), format!("--pad={pad}")]
        }
        Some(ImportTarget::NewPad { track, note }) => {
            vec![format!("--drums={track}"), format!("--note={note}")]
        }
    });
    if let Some(seen) = seen {
        line.push(format!("--seen={seen}"));
    }
    line
}

pub(crate) fn sound_search_words(
    query: &SoundQuery,
    limit: Option<u32>,
    after: Option<&SoundCursor>,
) -> Vec<String> {
    let mut line = words(&["sound-search"]);
    let mut say = |name: &str, value: Option<String>| {
        line.extend(value.map(|value| format!("--{name}={value}")));
    };
    say("min-seconds", query.min_seconds.map(|it| it.to_string()));
    say("max-seconds", query.max_seconds.map(|it| it.to_string()));
    say("sample-rate", query.sample_rate.map(|it| it.to_string()));
    say("channels", query.channels.map(|it| it.to_string()));
    say("limit", limit.map(|it| it.to_string()));
    say("after", after.map(ToString::to_string));
    if !query.words.is_empty() {
        line.extend(["--".to_owned(), query.words.clone()]);
    }
    line
}

pub(crate) fn sample_outline_words(
    asset: &impl ToString,
    part: Option<&OutlinePart>,
) -> Vec<String> {
    let mut line = words(&["sample-outline", &asset.to_string()]);
    if let Some(OutlinePart { start, end, points }) = part {
        line.extend([
            format!("--start={start}"),
            format!("--end={end}"),
            format!("--points={points}"),
        ]);
    }
    line
}
