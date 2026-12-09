//! Experimental adaptive fusion of whisper.cpp extended JSON and RTTM.
use super::{Cue, Tracks};
use crate::Result;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

const EXCLUSIVE_MS: u64 = 500;
// Qualified vocabulary: multilingual Whisper small. Other vocabularies require qualification.
const FIRST_CONTROL_ID: u32 = 50257;

#[derive(Deserialize)]
struct Extended {
    model: Model,
    transcription: Vec<Segment>,
}

#[derive(Deserialize)]
struct Model {
    #[serde(rename = "type")]
    kind: String,
    multilingual: bool,
    vocab: u32,
}

#[derive(Deserialize)]
struct Offsets {
    from: u64,
    to: u64,
}

#[derive(Deserialize)]
struct Segment {
    offsets: Offsets,
    text: String,
    tokens: Vec<Token>,
}

#[derive(Deserialize)]
struct Token {
    text: String,
    offsets: Offsets,
    id: u32,
    t_dtw: i64,
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Time with exactly one active speaker inside this cue. Overlap is not exclusive speech.
fn is_mixed(cue: &Cue, tracks: &Tracks) -> bool {
    let mut events: BTreeMap<u64, Vec<(&str, bool)>> = BTreeMap::new();
    for (speaker, intervals) in tracks {
        for &(from, to) in intervals {
            let a = from.max(cue.start);
            let b = to.min(cue.end);
            if a < b {
                events.entry(a).or_default().push((speaker, true));
                events.entry(b).or_default().push((speaker, false));
            }
        }
    }
    let mut active = BTreeSet::new();
    let mut exclusive: BTreeMap<&str, u64> = BTreeMap::new();
    let mut previous = cue.start;
    for (at, changes) in events {
        if active.len() == 1 {
            if let Some(&speaker) = active.first() {
                *exclusive.entry(speaker).or_default() += at - previous;
            }
        }
        for (speaker, starts) in changes {
            if starts {
                active.insert(speaker);
            } else {
                active.remove(speaker);
            }
        }
        previous = at;
    }
    exclusive.values().filter(|&&ms| ms >= EXCLUSIVE_MS).count() >= 2
}

/// Group lexical token characters at whitespace boundaries. A token containing
/// multiple words contributes its envelope to each word, without inventing timing.
fn words(segment: &Segment, cue: &Cue) -> Result<Vec<Cue>> {
    if segment.offsets.from != cue.start
        || segment.offsets.to != cue.end
        || normalize(&segment.text) != cue.text
        || segment.tokens.is_empty()
    {
        return Err("extended JSON/SRT segment mismatch".into());
    }
    let mut reconstructed = String::new();
    let mut result = Vec::new();
    let mut current: Option<Cue> = None;
    let mut previous = cue.start;
    for token in &segment.tokens {
        if token.t_dtw != -1 {
            return Err("DTW token timestamps are not supported in adaptive fusion".into());
        }
        if token.id >= 51865 {
            return Err("token ID outside qualified vocabulary".into());
        }
        if token.id >= FIRST_CONTROL_ID {
            continue;
        }
        let a = token.offsets.from;
        let b = token.offsets.to;
        if a < previous || b < a || b > cue.end {
            return Err("invalid or non-monotonic lexical token offsets".into());
        }
        previous = b;
        reconstructed.push_str(&token.text);
        for ch in token.text.chars() {
            if ch.is_whitespace() {
                if let Some(word) = current.take() {
                    result.push(word);
                }
            } else {
                let word = current.get_or_insert_with(|| Cue {
                    start: a,
                    end: b,
                    text: String::new(),
                });
                word.end = b;
                word.text.push(ch);
            }
        }
    }
    if let Some(word) = current {
        result.push(word);
    }
    if reconstructed != segment.text
        || result.is_empty()
        || result
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            != cue.text
    {
        return Err("lexical tokens do not reconstruct the SRT text".into());
    }
    Ok(result)
}

/// Validate all segments before inference, even those not selected for fine fusion.
pub(super) fn parse(text: &str, cues: &[Cue]) -> Result<Vec<Vec<Cue>>> {
    let json: Extended =
        serde_json::from_str(text).map_err(|_| "invalid whisper.cpp extended JSON schema")?;
    if json.model.kind != "small" || !json.model.multilingual || json.model.vocab != 51865 {
        return Err(
            "adaptive fusion currently requires multilingual Whisper small (vocab 51865)".into(),
        );
    }
    if json.transcription.len() != cues.len() {
        return Err("extended JSON/SRT segment count mismatch".into());
    }
    json.transcription
        .iter()
        .zip(cues)
        .map(|(segment, cue)| words(segment, cue))
        .collect()
}

pub(super) fn adapt(cues: Vec<Cue>, groups: Vec<Vec<Cue>>, tracks: &Tracks) -> Vec<Cue> {
    let mut mixed = 0;
    let mut fine_groups = 0;
    let total = cues.len();
    let mut output = Vec::new();
    for (cue, words) in cues.into_iter().zip(groups) {
        if is_mixed(&cue, tracks) {
            mixed += 1;
            fine_groups += words.len();
            output.extend(words);
        } else {
            output.push(cue);
        }
    }
    eprintln!("Adaptive fusion: {mixed}/{total} mixed cues; {fine_groups} fine groups");
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diarization::{classify, parse_rttm, render};

    fn cue() -> Cue {
        Cue {
            start: 0,
            end: 2000,
            text: "bonjour monde !".into(),
        }
    }

    fn extended() -> serde_json::Value {
        serde_json::json!({
            "model": {"type":"small","multilingual":true,"vocab":51865},
            "transcription": [{"offsets":{"from":0,"to":2000},"text":" bonjour monde !", "tokens":[
                {"id":50364,"text":"[_BEG_]","offsets":{"from":0,"to":0},"t_dtw":-1},
                {"id":10,"text":" bon","offsets":{"from":0,"to":250},"t_dtw":-1},
                {"id":11,"text":"jour","offsets":{"from":250,"to":900},"t_dtw":-1},
                {"id":12,"text":" monde","offsets":{"from":1100,"to":1800},"t_dtw":-1},
                {"id":13,"text":" !","offsets":{"from":1900,"to":1900},"t_dtw":-1}
            ]}]
        })
    }

    #[test]
    fn exclusive_speech_triggers_fine_fusion_and_preserves_words() {
        let tracks = parse_rttm(
            "SPEAKER a 1 0 1 <NA> <NA> a <NA> <NA>\nSPEAKER a 1 1 1 <NA> <NA> b <NA> <NA>\n",
        )
        .unwrap();
        let groups = parse(&extended().to_string(), &[cue()]).unwrap();
        assert_eq!(groups[0][0].text, "bonjour");
        assert_eq!((groups[0][0].start, groups[0][0].end), (0, 900));
        let fine = adapt(vec![cue()], groups, &tracks);
        assert_eq!(
            fine.iter()
                .map(|c| classify(c, &tracks))
                .collect::<Vec<_>>(),
            ["a", "b", "AMBIGUOUS"]
        );
        let markdown = String::from_utf8(render(&fine, &tracks).unwrap()).unwrap();
        assert!(markdown.contains("\n\nbonjour\n\n**b**"));
        assert!(markdown.ends_with("\n\n!\n\n"));
    }

    #[test]
    fn one_token_can_cover_multiple_words_without_text_loss() {
        let mut j = extended();
        j["transcription"][0]["tokens"] = serde_json::json!([
            {"id":10,"text":" bonjour monde !","offsets":{"from":0,"to":2000},"t_dtw":-1}
        ]);
        let groups = parse(&j.to_string(), &[cue()]).unwrap();
        assert_eq!(groups[0].len(), 3);
        assert!(groups[0]
            .iter()
            .all(|word| word.start == 0 && word.end == 2000));
        assert_eq!(
            groups[0]
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>(),
            ["bonjour", "monde", "!"]
        );
    }

    #[test]
    fn full_overlap_does_not_trigger_fine_fusion() {
        let tracks = parse_rttm(
            "SPEAKER a 1 0 2 <NA> <NA> a <NA> <NA>\nSPEAKER a 1 0 2 <NA> <NA> b <NA> <NA>\n",
        )
        .unwrap();
        let expected = render(&[cue()], &tracks).unwrap();
        let groups = parse(&extended().to_string(), &[cue()]).unwrap();
        let fine = adapt(vec![cue()], groups, &tracks);
        assert_eq!(render(&fine, &tracks).unwrap(), expected);
    }

    #[test]
    fn exact_exclusive_threshold_and_overlap_exclusion() {
        let tracks = parse_rttm(
            "SPEAKER a 1 0 1.5 <NA> <NA> a <NA> <NA>\nSPEAKER a 1 0.5 1.5 <NA> <NA> b <NA> <NA>\n",
        )
        .unwrap();
        assert!(is_mixed(&cue(), &tracks));
        let tracks = parse_rttm("SPEAKER a 1 0 1.5 <NA> <NA> a <NA> <NA>\nSPEAKER a 1 0.499 1.501 <NA> <NA> b <NA> <NA>\n").unwrap();
        assert!(!is_mixed(&cue(), &tracks));
    }

    #[test]
    fn mismatches_are_rejected_without_fallback() {
        let mut j = extended();
        j["transcription"][0]["text"] = serde_json::json!("other");
        assert!(parse(&j.to_string(), &[cue()]).is_err());
        let mut j = extended();
        j["transcription"][0]["tokens"][2]["offsets"]["from"] = serde_json::json!(1);
        assert!(parse(&j.to_string(), &[cue()]).is_err());
        let mut j = extended();
        j["transcription"][0]["tokens"][2]["text"] = serde_json::json!("oops");
        assert!(parse(&j.to_string(), &[cue()]).is_err());
        let mut j = extended();
        j["transcription"][0]["tokens"][2]["t_dtw"] = serde_json::json!(10);
        assert!(parse(&j.to_string(), &[cue()]).is_err());
        let mut j = extended();
        j["transcription"][0]["tokens"][0]["id"] = serde_json::json!(999999);
        assert!(parse(&j.to_string(), &[cue()]).is_err());
        let mut j = extended();
        j["model"]["multilingual"] = serde_json::json!(false);
        assert!(parse(&j.to_string(), &[cue()]).is_err());
        assert!(parse(&extended().to_string(), &[]).is_err());
    }
}
