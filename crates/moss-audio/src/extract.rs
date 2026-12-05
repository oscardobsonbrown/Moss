use moss_core::recordings::TranscriptSegment;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Minimum spoken word count before running automatic AI note extraction.
/// Short voice checks or brief clips save only the Transcript block without padded AI notes.
pub const MIN_WORDS_FOR_NOTES: usize = 25;
const EXTRACT_TIMEOUT_SHORT: Duration = Duration::from_secs(30);
const EXTRACT_TIMEOUT_LONG: Duration = Duration::from_secs(120);
const LONG_TRANSCRIPT_CHAR_THRESHOLD: usize = 8_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteSection {
    pub heading: String,
    pub bullets: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedNotes {
    pub sections: Vec<NoteSection>,
    pub action_items: Vec<String>,
    /// Indicates which local engine produced the extraction ("foundation_models", "extractive_local", or "skipped_short").
    pub engine: String,
}

#[derive(Serialize)]
struct HelperExtractInput<'a> {
    manual_notes: &'a [String],
    segments: Vec<HelperSegment<'a>>,
}

#[derive(Serialize)]
struct HelperSegment<'a> {
    text: &'a str,
}

#[derive(Deserialize)]
struct HelperExtractOutput {
    #[serde(default)]
    sections: Vec<HelperSection>,
    #[serde(default)]
    action_items: Vec<String>,
}

#[derive(Deserialize)]
struct HelperSection {
    heading: String,
    #[serde(default)]
    bullets: Vec<String>,
}

fn word_count(segments: &[TranscriptSegment]) -> usize {
    segments
        .iter()
        .map(|s| s.text.split_whitespace().count())
        .sum()
}

/// Strip accidental bracketed IDs (like `[uuid]`), trailing timestamps like `(00:03)`,
/// and redundant whitespace from model output.
fn sanitize_prose(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0usize;
    for ch in raw.chars() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
            }
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_start_matches(['-', '*', '•']).trim();
    if let Some(open) = trimmed.rfind(" (") {
        let tail = &trimmed[open + 2..];
        if let Some(inner) = tail.strip_suffix(')')
            && !inner.is_empty()
            && inner.contains(':')
            && inner.chars().all(|c| c.is_ascii_digit() || c == ':')
        {
            return trimmed[..open].trim().to_owned();
        }
    }
    trimmed.to_owned()
}

/// Extract adaptive topic-organized notes and explicit action items locally.
/// Skips short/trivial clips (< 25 words) so test recordings never produce padded AI notes.
pub fn extract_notes(
    helper_path: Option<&Path>,
    manual_notes: &[String],
    segments: &[TranscriptSegment],
) -> ExtractedNotes {
    if segments.is_empty() || word_count(segments) < MIN_WORDS_FOR_NOTES {
        return ExtractedNotes {
            sections: Vec::new(),
            action_items: Vec::new(),
            engine: "skipped_short".into(),
        };
    }

    if let Some(helper) = helper_path.filter(|p| p.is_file())
        && let Some(result) = run_foundation_models_helper(helper, manual_notes, segments)
    {
        return result;
    }

    extract_deterministic(manual_notes, segments)
}

fn run_foundation_models_helper(
    helper: &Path,
    manual_notes: &[String],
    segments: &[TranscriptSegment],
) -> Option<ExtractedNotes> {
    let payload = HelperExtractInput {
        manual_notes,
        segments: segments
            .iter()
            .map(|s| HelperSegment { text: &s.text })
            .collect(),
    };
    let input_json = serde_json::to_vec(&payload).ok()?;

    let mut child = Command::new(helper)
        .arg("extract")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&input_json);
    }
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });

    let total_chars: usize = segments.iter().map(|s| s.text.len()).sum();
    let timeout = if total_chars > LONG_TRANSCRIPT_CHAR_THRESHOLD {
        EXTRACT_TIMEOUT_LONG
    } else {
        EXTRACT_TIMEOUT_SHORT
    };
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }

    let out_bytes = reader.join().ok()?;
    let parsed: HelperExtractOutput = serde_json::from_slice(&out_bytes).ok()?;

    let sections: Vec<NoteSection> = parsed
        .sections
        .into_iter()
        .filter_map(|sec| {
            let heading = sanitize_prose(&sec.heading);
            let bullets: Vec<String> = sec
                .bullets
                .into_iter()
                .map(|b| sanitize_prose(&b))
                .filter(|b| !b.is_empty())
                .collect();
            if heading.is_empty() || bullets.is_empty() {
                return None;
            }
            Some(NoteSection { heading, bullets })
        })
        .collect();

    let action_items: Vec<String> = parsed
        .action_items
        .into_iter()
        .map(|text| sanitize_prose(&text))
        .filter(|text| !text.is_empty())
        .collect();

    Some(ExtractedNotes {
        sections,
        action_items,
        engine: "foundation_models".into(),
    })
}

/// Pure-Rust deterministic fallback extractor grounded in manual notes + transcript lines.
pub fn extract_deterministic(
    manual_notes: &[String],
    segments: &[TranscriptSegment],
) -> ExtractedNotes {
    if segments.is_empty() || word_count(segments) < MIN_WORDS_FOR_NOTES {
        return ExtractedNotes {
            sections: Vec::new(),
            action_items: Vec::new(),
            engine: "skipped_short".into(),
        };
    }

    let manual_keywords: HashSet<String> = manual_notes
        .iter()
        .flat_map(|line| {
            line.split(|c: char| !c.is_alphanumeric())
                .map(str::to_lowercase)
                .filter(|w| w.len() >= 4)
        })
        .collect();

    let action_cues = [
        "action item",
        "i'll ",
        "i will ",
        "we'll ",
        "we will ",
        "follow up",
        "by friday",
        "by monday",
        "next week",
        "tomorrow",
    ];
    let decision_cues = [
        "agreed", "decided", "decision", "target", "goal", "plan ", "confirm", "ship ",
    ];

    let mut action_items = Vec::new();
    let mut scored_points: Vec<(i32, u64, String)> = Vec::new();
    let mut seen_action_ids = HashSet::new();

    for seg in segments {
        let trimmed = seg.text.trim();
        if trimmed.len() < 16 {
            continue;
        }
        let lower = trimmed.to_lowercase();
        let is_action = action_cues.iter().any(|cue| lower.contains(cue));
        if is_action && action_items.len() < 5 {
            action_items.push(clean_sentence(trimmed));
            seen_action_ids.insert(seg.id.clone());
        }

        let mut score = 0i32;
        if decision_cues.iter().any(|cue| lower.contains(cue)) {
            score += 3;
        }
        let overlap = trimmed
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|w| manual_keywords.contains(w))
            .count() as i32;
        score += overlap * 2;
        if trimmed.len() >= 36 {
            score += 1;
        }
        if !seen_action_ids.contains(&seg.id) {
            scored_points.push((score, seg.start_ms, clean_sentence(trimmed)));
        }
    }

    scored_points.sort_by_key(|b| std::cmp::Reverse(b.0));
    let mut top_points: Vec<(u64, String)> = scored_points
        .into_iter()
        .take(5)
        .map(|(_, ts, text)| (ts, text))
        .collect();
    top_points.sort_by_key(|(ts, _)| *ts);

    let bullets: Vec<String> = top_points.into_iter().map(|(_, t)| t).collect();
    let heading = manual_notes
        .first()
        .map(|n| {
            n.trim()
                .trim_start_matches(['#', '-', '*', '•'])
                .trim()
                .to_owned()
        })
        .filter(|h| !h.is_empty() && h.len() <= 48)
        .unwrap_or_else(|| "Discussion".into());

    let sections = if bullets.is_empty() {
        Vec::new()
    } else {
        vec![NoteSection { heading, bullets }]
    };

    ExtractedNotes {
        sections,
        action_items,
        engine: "extractive_local".into(),
    }
}

fn clean_sentence(raw: &str) -> String {
    let cleaned = sanitize_prose(raw);
    let trimmed = cleaned.trim().trim_end_matches(['.', '!', '?']).trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(id: &str, start_ms: u64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            id: id.into(),
            recording_id: "r1".into(),
            sort_order: 0,
            start_ms,
            end_ms: start_ms + 3000,
            channel: 0,
            text: text.into(),
        }
    }

    #[test]
    fn short_clips_skip_ai_note_extraction() {
        let segs = vec![
            seg("s1", 1000, "Hello? Tuesday?"),
            seg("s2", 3000, "This is a recording."),
        ];
        let out = extract_notes(None, &[], &segs);
        assert_eq!(out.engine, "skipped_short");
        assert!(out.sections.is_empty());
        assert!(out.action_items.is_empty());
    }

    #[test]
    fn sanitizer_strips_brackets_and_timestamps() {
        assert_eq!(
            sanitize_prose("Move launch to Tuesday [cf8bd8ad-b80a-46e3-8da8-aa6b1ef4b0da] (00:05)"),
            "Move launch to Tuesday"
        );
    }

    #[test]
    fn deterministic_extractor_builds_topic_section_and_real_actions() {
        let manual = vec!["Desktop performance".into()];
        let segs = vec![
            seg(
                "s1",
                2000,
                "Agreed, we should keep page open latency well below 8.8 ms on all notes even with one hundred thousand pages.",
            ),
            seg(
                "s2",
                7000,
                "I'll benchmark local Whisper Turbo on Apple Silicon and share the release numbers by Friday.",
            ),
            seg(
                "s3",
                11000,
                "We also decided to store saved recordings as ordinary blocks inside the document body.",
            ),
        ];

        let out = extract_deterministic(&manual, &segs);
        assert_eq!(out.engine, "extractive_local");
        assert_eq!(out.sections.len(), 1);
        assert_eq!(out.sections[0].heading, "Desktop performance");
        assert!(!out.sections[0].bullets.is_empty());
        assert!(out.action_items.iter().any(|a| a.contains("benchmark")));
    }
}
