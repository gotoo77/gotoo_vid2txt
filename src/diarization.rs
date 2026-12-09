//! Optional local speaker diarization from an existing, time-aligned SRT.
mod fine;
use crate::{
    output::{write_transcript, OutputTargets},
    pipeline::private_workspace,
    Result,
};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug)]
struct Cue {
    start: u64,
    end: u64,
    text: String,
}

type Tracks = BTreeMap<String, Vec<(u64, u64)>>;

fn timestamp(s: &str) -> Result<u64> {
    let (h, rest) = s.split_once(':').ok_or("invalid SRT timestamp")?;
    let (m, rest) = rest.split_once(':').ok_or("invalid SRT timestamp")?;
    let (sec, ms) = rest.split_once([',', '.']).ok_or("invalid SRT timestamp")?;
    if h.len() < 2
        || m.len() != 2
        || sec.len() != 2
        || ms.len() != 3
        || ![h, m, sec, ms]
            .iter()
            .all(|v| v.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("invalid SRT timestamp".into());
    }
    let (h, m, sec, ms): (u64, u64, u64, u64) = (h.parse()?, m.parse()?, sec.parse()?, ms.parse()?);
    if m >= 60 || sec >= 60 {
        return Err("invalid SRT timestamp".into());
    }
    h.checked_mul(3_600_000)
        .and_then(|v| v.checked_add(m * 60_000 + sec * 1000 + ms))
        .ok_or_else(|| "SRT timestamp overflow".into())
}

fn parse_srt(text: &str) -> Result<Vec<Cue>> {
    let mut cues: Vec<Cue> = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .chain(std::iter::once(""))
    {
        if !line.trim().is_empty() {
            block.push(line);
            continue;
        }
        if block.is_empty() {
            continue;
        }
        let timing = block.get(1).ok_or("missing SRT timing")?;
        let (a, b) = timing.split_once("-->").ok_or("invalid SRT timing")?;
        let start = timestamp(a.trim())?;
        let end = timestamp(b.split_whitespace().next().ok_or("missing SRT end")?)?;
        let text = block[2..]
            .iter()
            .flat_map(|l| l.split_whitespace())
            .collect::<Vec<_>>()
            .join(" ");
        if block[0].trim().parse::<u64>().is_err()
            || start >= end
            || text.is_empty()
            || cues.last().is_some_and(|c| start < c.start)
        {
            return Err("invalid SRT cue duration, order, index or text".into());
        }
        cues.push(Cue { start, end, text });
        block.clear();
    }
    if cues.is_empty() {
        return Err("empty SRT".into());
    }
    Ok(cues)
}

fn seconds_ms(value: &str) -> Result<u64> {
    let x = value.parse::<f64>()? * 1000.0;
    if !x.is_finite() || x < 0.0 || x >= u64::MAX as f64 {
        return Err("invalid RTTM time".into());
    }
    Ok(x.round_ties_even() as u64)
}

fn parse_rttm(text: &str) -> Result<Tracks> {
    let mut tracks = Tracks::new();
    let mut recording = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p: Vec<_> = line.split_whitespace().collect();
        if p[0] != "SPEAKER" {
            continue;
        }
        if p.len() < 8 {
            return Err("invalid RTTM SPEAKER row".into());
        }
        let key = (p[1], p[2]);
        if recording.is_some_and(|previous| previous != key) {
            return Err("RTTM must contain a single recording/channel".into());
        }
        recording = Some(key);
        let start = seconds_ms(p[3])?;
        let duration = seconds_ms(p[4])?;
        let end = start
            .checked_add(duration)
            .ok_or("RTTM interval overflow")?;
        if duration == 0
            || matches!(p[7], "UNKNOWN" | "AMBIGUOUS")
            || !p[7]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("invalid RTTM interval or speaker ID".into());
        }
        tracks
            .entry(p[7].to_owned())
            .or_default()
            .push((start, end));
    }
    if tracks.is_empty() {
        return Err("empty RTTM: no speaker intervals".into());
    }
    for intervals in tracks.values_mut() {
        intervals.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (a, b) in intervals.drain(..) {
            if let Some(last) = merged.last_mut() {
                if a <= last.1 {
                    last.1 = last.1.max(b);
                    continue;
                }
            }
            merged.push((a, b));
        }
        *intervals = merged;
    }
    Ok(tracks)
}

fn classify<'a>(cue: &Cue, tracks: &'a Tracks) -> &'a str {
    if cue.start == cue.end {
        return "AMBIGUOUS";
    }
    let mut best = 0.0_f64;
    let mut second = 0.0_f64;
    let mut speaker = "UNKNOWN";
    for (name, intervals) in tracks {
        let overlap: u64 = intervals
            .iter()
            .map(|&(a, b)| cue.end.min(b).saturating_sub(cue.start.max(a)))
            .sum();
        let coverage = overlap as f64 / (cue.end - cue.start) as f64;
        if coverage > best {
            second = best;
            best = coverage;
            speaker = name;
        } else {
            second = second.max(coverage);
        }
    }
    if best == 0.0 {
        "UNKNOWN"
    } else if best < 0.5 || best - second < 0.2 {
        "AMBIGUOUS"
    } else {
        speaker
    }
}

fn stamp(ms: u64) -> String {
    let s = ms / 1000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        s / 3600,
        s / 60 % 60,
        s % 60,
        ms % 1000
    )
}

fn render(cues: &[Cue], tracks: &Tracks) -> Result<Vec<u8>> {
    let mut blocks: Vec<(&str, u64, u64, String)> = Vec::new();
    for cue in cues {
        let speaker = classify(cue, tracks);
        if let Some(last) = blocks.last_mut() {
            if last.0 == speaker {
                last.2 = last.2.max(cue.end);
                last.3.push(' ');
                last.3.push_str(&cue.text);
                continue;
            }
        }
        blocks.push((speaker, cue.start, cue.end, cue.text.clone()));
    }
    let mut out = String::from("# Dialogue acoustique\n\n> Attributions automatiques par recouvrement temporel; identité non vérifiée. UNKNOWN = aucune intersection; AMBIGUOUS = couverture ou marge insuffisante.\n\n");
    for (speaker, start, end, text) in blocks {
        write!(
            out,
            "**{speaker}** [{} - {}]\n\n{text}\n\n",
            stamp(start),
            stamp(end)
        )?;
    }
    Ok(out.into_bytes())
}

/// Produce a dialogue using a pre-existing SRT and either RTTM or local NeMo Speech.
/// The caller is responsible for matching the audio and SRT time bases.
/// Never overwrites an existing output, and never invokes Whisper.
pub fn run(
    audio: &Path,
    srt: &Path,
    output: &Path,
    existing_rttm: Option<&Path>,
    executable: &Path,
    device: Option<&str>,
) -> Result<()> {
    run_with_fine(audio, srt, output, existing_rttm, executable, device, None)
}

/// Optional adaptive fusion using validated extended Whisper JSON.
/// The default path is identical to the simple SRT/RTTM fusion.
/// A supplied JSON must match every SRT segment before inference can start.
pub fn run_with_fine(
    audio: &Path,
    srt: &Path,
    output: &Path,
    existing_rttm: Option<&Path>,
    executable: &Path,
    device: Option<&str>,
    fine_json: Option<&Path>,
) -> Result<()> {
    if !audio.is_file() || !srt.is_file() {
        return Err("audio and SRT must be existing local files".into());
    }
    let inputs = FusionInput::load(srt, fine_json)?;
    let mut protected = vec![audio, srt, executable];
    protected.extend(fine_json);
    protected.extend(existing_rttm);
    let targets = OutputTargets::prepare(output, None, false, &protected)?;
    let bytes = render_loaded(inputs, audio, existing_rttm, executable, device)?;
    write_transcript(&bytes, &targets)
}

struct FusionInput {
    cues: Vec<Cue>,
    fine_groups: Option<Vec<Vec<Cue>>>,
}

impl FusionInput {
    fn load(srt: &Path, fine_json: Option<&Path>) -> Result<Self> {
        let cues = parse_srt(&fs::read_to_string(srt)?)?;
        let fine_groups = fine_json
            .map(|path| fine::parse(&fs::read_to_string(path)?, &cues))
            .transpose()?;
        Ok(Self { cues, fine_groups })
    }
}

/// Integrated path: render in memory, without publishing an intermediate dialogue.
/// The pipeline owns the single final output and the normalized audio workspace.
pub(crate) fn render_from_files(
    audio: &Path,
    srt: &Path,
    fine_json: Option<&Path>,
    executable: &Path,
    device: &str,
) -> Result<Vec<u8>> {
    let inputs = FusionInput::load(srt, fine_json)?;
    render_loaded(inputs, audio, None, executable, Some(device))
}

fn render_loaded(
    inputs: FusionInput,
    audio: &Path,
    existing_rttm: Option<&Path>,
    executable: &Path,
    device: Option<&str>,
) -> Result<Vec<u8>> {
    let FusionInput { cues, fine_groups } = inputs;
    let tracks = if let Some(rttm) = existing_rttm {
        if device.is_some() {
            return Err("device cannot be supplied with an existing RTTM".into());
        }
        parse_rttm(&fs::read_to_string(rttm)?)?
    } else {
        let device = device
            .filter(|d| !d.trim().is_empty() && !d.starts_with('-'))
            .ok_or("explicit device required for NeMo Speech")?;
        let scratch = private_workspace()?;
        let rttm = scratch.path().join("speakers.rttm");
        let status = Command::new(executable)
            .arg("diarize")
            .arg(audio.canonicalize()?)
            .args([
                "--model",
                "nemotron-3-diarization",
                "--device",
                device,
                "--preset",
                "v3-streaming",
                "--format",
                "rttm",
                "--output",
            ])
            .arg(&rttm)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(format!("NeMo Speech diarization failed ({status})").into());
        }
        parse_rttm(&fs::read_to_string(rttm)?)?
    };
    let cues = match fine_groups {
        Some(groups) => fine::adapt(cues, groups, &tracks),
        None => cues,
    };
    render(&cues, &tracks)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "1\n00:00:00,000 --> 00:00:01,000\nhello\n\n2\n00:00:01,000 --> 00:00:02,000\nworld\n\n3\n00:00:02,000 --> 00:00:03,000\nunclear\n\n4\n00:00:03,000 --> 00:00:04,000\nsilence\n";
    const RTTM: &str = "SPEAKER audio 1 0 0.7 <NA> <NA> speaker_1 <NA> <NA>\nSPEAKER audio 1 0.3 0.7 <NA> <NA> speaker_1 <NA> <NA>\nSPEAKER audio 1 1 1 <NA> <NA> speaker_2 <NA> <NA>\nSPEAKER audio 1 2 0.7 <NA> <NA> speaker_1 <NA> <NA>\nSPEAKER audio 1 2 0.7 <NA> <NA> speaker_2 <NA> <NA>\n";

    #[test]
    fn union_and_all_labels_preserve_text() {
        let cues = parse_srt(SRT).unwrap();
        let tracks = parse_rttm(RTTM).unwrap();
        assert_eq!(tracks["speaker_1"][0], (0, 1000));
        assert_eq!(
            cues.iter()
                .map(|c| classify(c, &tracks))
                .collect::<Vec<_>>(),
            ["speaker_1", "speaker_2", "AMBIGUOUS", "UNKNOWN"]
        );
        let text = String::from_utf8(render(&cues, &tracks).unwrap()).unwrap();
        assert!(text.contains("\n\nhello\n\n**speaker_2**"));
        assert!(text.ends_with("\n\nsilence\n\n"));
    }

    #[test]
    fn invalid_inputs_fail_closed() {
        assert!(parse_srt("").is_err());
        assert!(parse_srt(&SRT.replace("00:00:01,000", "00:00:00,000")).is_err());
        assert!(parse_rttm("").is_err());
        assert!(parse_rttm(&RTTM.replace("0.7", "NaN")).is_err());
        assert!(parse_rttm(&format!(
            "{RTTM}SPEAKER other 1 0 1 <NA> <NA> x <NA> <NA>\n"
        ))
        .is_err());
    }

    #[test]
    fn offline_replay_and_output_protection() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("audio.wav");
        let srt = dir.path().join("input.srt");
        let rttm = dir.path().join("input.rttm");
        let out = dir.path().join("output.md");
        fs::write(&audio, b"placeholder").unwrap();
        fs::write(&srt, SRT).unwrap();
        fs::write(&rttm, RTTM).unwrap();
        let missing = dir.path().join("missing-executable");
        run(&audio, &srt, &out, Some(&rttm), &missing, None).unwrap();
        let original = fs::read(&out).unwrap();
        assert!(run(&audio, &srt, &out, None, &missing, Some("cuda:0")).is_err());
        assert_eq!(fs::read(&out).unwrap(), original);
        assert!(run(&audio, &srt, &audio, Some(&rttm), &missing, None).is_err());
        assert_eq!(fs::read(&audio).unwrap(), b"placeholder");
    }

    #[cfg(unix)]
    #[test]
    fn external_backend_success_and_failure() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("audio file.wav");
        let srt = dir.path().join("input.srt");
        let out = dir.path().join("output.md");
        let failed = dir.path().join("failed.md");
        let tool = dir.path().join("fake nemo");
        fs::write(&audio, b"placeholder").unwrap();
        fs::write(&srt, SRT).unwrap();
        fs::write(&tool, format!("#!/bin/sh\n[ \"$1\" = diarize ] || exit 7\nfor last do :; done\ncat > \"$last\" <<'RTTM'\n{RTTM}RTTM\n")).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
        run(&audio, &srt, &out, None, &tool, Some("cuda:0")).unwrap();
        assert!(fs::read_to_string(&out).unwrap().contains("**speaker_2**"));
        fs::write(&tool, "#!/bin/sh\nexit 9\n").unwrap();
        assert!(run(&audio, &srt, &failed, None, &tool, Some("cuda:0")).is_err());
        assert!(!failed.exists());
    }
}
