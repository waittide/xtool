//! Shared subtitle parsing and multi-format / multi-mode exporting (SRT, VTT, ASS, TXT).
//!
//! Shared between `xtool-subtitle` (ASR transcription & editor) and `xtool-translate`
//! (subtitle translation projects).

use serde::{Deserialize, Serialize};

/// A single timed subtitle cue with optional speaker label and translation.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SubtitleCue {
    pub index: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
}

/// Supported subtitle export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleFormat {
    #[default]
    Srt,
    Vtt,
    Ass,
    Txt,
}

impl SubtitleFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Ass => "ass",
            Self::Txt => "txt",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Srt => "application/x-subrip; charset=utf-8",
            Self::Vtt => "text/vtt; charset=utf-8",
            Self::Ass => "text/x-ssa; charset=utf-8",
            Self::Txt => "text/plain; charset=utf-8",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "srt" => Some(Self::Srt),
            "vtt" | "webvtt" => Some(Self::Vtt),
            "ass" | "ssa" => Some(Self::Ass),
            "txt" => Some(Self::Txt),
            _ => None,
        }
    }
}

/// Content ordering mode for subtitle exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleExportMode {
    /// Original text only
    SourceOnly,
    /// Translated text only (falls back to source when untranslated)
    TargetOnly,
    /// Line 1: source, Line 2: target
    #[default]
    SourceThenTarget,
    /// Line 1: target, Line 2: source
    TargetThenSource,
}

/// Collapse embedded line breaks so each language renders cleanly as a single line.
fn single_line(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Resolve the 1 or 2 output lines for a cue according to `mode`.
fn resolve_lines(cue: &SubtitleCue, mode: SubtitleExportMode) -> Vec<String> {
    let src = single_line(&cue.text);
    let tgt = cue
        .translation
        .as_deref()
        .map(single_line)
        .filter(|s| !s.is_empty());

    match mode {
        SubtitleExportMode::SourceOnly => vec![src],
        SubtitleExportMode::TargetOnly => vec![tgt.unwrap_or(src)],
        SubtitleExportMode::SourceThenTarget => match tgt {
            Some(t) => vec![src, t],
            None => vec![src],
        },
        SubtitleExportMode::TargetThenSource => match tgt {
            Some(t) => vec![t, src],
            None => vec![src],
        },
    }
}

/// Export subtitle cues into the requested format and content mode.
pub fn export_subtitles(
    cues: &[SubtitleCue],
    format: SubtitleFormat,
    mode: SubtitleExportMode,
    title: Option<&str>,
) -> String {
    match format {
        SubtitleFormat::Srt => export_srt(cues, mode),
        SubtitleFormat::Vtt => export_vtt(cues, mode),
        SubtitleFormat::Ass => export_ass(cues, mode, title.unwrap_or("XTool Subtitles")),
        SubtitleFormat::Txt => export_txt(cues, mode),
    }
}

fn export_srt(cues: &[SubtitleCue], mode: SubtitleExportMode) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        let lines = resolve_lines(cue, mode);
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n",
            idx + 1,
            format_srt_time(cue.start_ms),
            format_srt_time(cue.end_ms),
            lines.join("\n")
        ));
    }
    out
}

fn export_vtt(cues: &[SubtitleCue], mode: SubtitleExportMode) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for (idx, cue) in cues.iter().enumerate() {
        let lines = resolve_lines(cue, mode);
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n",
            idx + 1,
            format_vtt_time(cue.start_ms),
            format_vtt_time(cue.end_ms),
            lines.join("\n")
        ));
    }
    out
}

fn escape_ass_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('\n', "\\N")
}

fn sanitize_ass_field(text: &str) -> String {
    text.replace([',', '\r', '\n'], " ").trim().to_string()
}

fn export_ass(cues: &[SubtitleCue], mode: SubtitleExportMode, title: &str) -> String {
    let clean_title = title.replace(['\r', '\n'], " ");
    let mut out = format!(
        "[Script Info]\n\
Title: {clean_title}\n\
ScriptType: v4.00+\n\
WrapStyle: 0\n\
ScaledBorderAndShadow: yes\n\
YCbCr Matrix: TV.709\n\
PlayResX: 1920\n\
PlayResY: 1080\n\
\n\
[V4+ Styles]\n\
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Default,Noto Sans CJK SC,58,&H00FFFFFF,&H000000FF,&H00141414,&H80000000,0,0,0,0,100,100,0,0,1,2.5,1,2,40,40,42,1\n\
Style: Secondary,Noto Sans CJK SC,44,&H00D8E6FF,&H000000FF,&H00141414,&H80000000,0,0,0,0,100,100,0,0,1,2.0,1,2,40,40,42,1\n\
\n\
[Events]\n\
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );

    for cue in cues {
        let lines = resolve_lines(cue, mode);
        let text = match lines.as_slice() {
            [] => String::new(),
            [first] => escape_ass_text(first),
            [first, second, ..] => format!(
                "{}\\N{{\\rSecondary}}{}",
                escape_ass_text(first),
                escape_ass_text(second)
            ),
        };
        let speaker = cue
            .speaker
            .as_deref()
            .map(sanitize_ass_field)
            .unwrap_or_default();
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,{},0,0,0,,{}\n",
            format_ass_time(cue.start_ms),
            format_ass_time(cue.end_ms),
            speaker,
            text
        ));
    }
    out
}

fn export_txt(cues: &[SubtitleCue], mode: SubtitleExportMode) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        let lines = resolve_lines(cue, mode);
        if idx > 0 && lines.len() > 1 {
            out.push('\n');
        }
        if let Some(ref speaker) = cue.speaker {
            let sp = speaker.trim();
            if !sp.is_empty() && !lines.is_empty() {
                out.push_str(&format!("[{sp}] {}\n", lines[0]));
                for rest in &lines[1..] {
                    out.push_str(rest);
                    out.push('\n');
                }
                continue;
            }
        }
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

pub fn format_srt_time(ms: u64) -> String {
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1_000;
    let rem = ms % 1_000;
    format!("{h:02}:{m:02}:{s:02},{rem:03}")
}

pub fn format_vtt_time(ms: u64) -> String {
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1_000;
    let rem = ms % 1_000;
    format!("{h:02}:{m:02}:{s:02}.{rem:03}")
}

pub fn format_ass_time(ms: u64) -> String {
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1_000;
    let cs = (ms % 1_000) / 10;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

/// Parse timestamp in `HH:MM:SS,mmm`, `HH:MM:SS.mmm`, `MM:SS.mmm`, or ASS `H:MM:SS.cc`.
pub fn parse_timestamp_ms(raw: &str) -> Option<u64> {
    let clean = raw.trim();
    let (hms, frac_str) = match clean.rsplit_once([',', '.']) {
        Some((a, b)) => (a, Some(b)),
        None => (clean, None),
    };
    let parts: Vec<&str> = hms.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [h, m, s] => (
            h.trim().parse::<u64>().ok()?,
            m.trim().parse::<u64>().ok()?,
            s.trim().parse::<u64>().ok()?,
        ),
        [m, s] => (
            0,
            m.trim().parse::<u64>().ok()?,
            s.trim().parse::<u64>().ok()?,
        ),
        _ => return None,
    };
    let ms = match frac_str {
        None => 0,
        Some(f) => {
            let digits: String = f.chars().take_while(|c| c.is_ascii_digit()).collect();
            match digits.len() {
                0 => 0,
                1 => digits.parse::<u64>().ok()? * 100,
                2 => digits.parse::<u64>().ok()? * 10,
                _ => digits[..3].parse::<u64>().ok()?,
            }
        }
    };
    Some(h * 3_600_000 + m * 60_000 + s * 1_000 + ms)
}

/// Parse SRT or WebVTT content into timed `SubtitleCue`s.
pub fn parse_srt_or_vtt(input: &str) -> Vec<SubtitleCue> {
    let normalized = input.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        if lines[0].starts_with("WEBVTT")
            || lines[0].starts_with("NOTE")
            || lines[0].starts_with("STYLE")
            || lines[0].starts_with("REGION")
        {
            continue;
        }
        let Some(arrow_pos) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let timing_line = lines[arrow_pos];
        let Some((left, right)) = timing_line.split_once("-->") else {
            continue;
        };
        let start_token = left.split_whitespace().next().unwrap_or("");
        let end_token = right.split_whitespace().next().unwrap_or("");
        let (Some(start_ms), Some(end_ms)) = (
            parse_timestamp_ms(start_token),
            parse_timestamp_ms(end_token),
        ) else {
            continue;
        };
        let text = lines[arrow_pos + 1..].join("\n").trim().to_string();
        if text.is_empty() {
            continue;
        }
        cues.push(SubtitleCue {
            index: (cues.len() as u64) + 1,
            start_ms,
            end_ms,
            speaker: None,
            text,
            translation: None,
        });
    }
    cues
}

/// Strip ASS override tags `{...}` and convert `\N` / `\n` to newlines.
fn clean_ass_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0usize;
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '\\' if depth == 0 && i + 1 < chars.len() => match chars[i + 1] {
                'N' | 'n' => {
                    out.push('\n');
                    i += 1;
                }
                'h' => {
                    out.push(' ');
                    i += 1;
                }
                other => {
                    out.push(other);
                    i += 1;
                }
            },
            c if depth == 0 => out.push(c),
            _ => {}
        }
        i += 1;
    }
    out.trim().to_string()
}

/// Parse ASS/SSA `[Events]` `Dialogue:` lines into `SubtitleCue`s.
pub fn parse_ass(input: &str) -> Vec<SubtitleCue> {
    let normalized = input.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut in_events = false;
    let mut format_cols: Vec<String> = Vec::new();
    let mut cues = Vec::new();

    for raw_line in normalized.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_events = line.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Format:") {
            format_cols = rest
                .split(',')
                .map(|c| c.trim().to_ascii_lowercase())
                .collect();
            continue;
        }
        let Some(rest) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        let col_count = if format_cols.is_empty() {
            10
        } else {
            format_cols.len()
        };
        let fields: Vec<&str> = rest.trim().splitn(col_count, ',').collect();
        if fields.len() < col_count {
            continue;
        }
        let idx_of = |name: &str, fallback: usize| -> usize {
            format_cols
                .iter()
                .position(|c| c == name)
                .unwrap_or(fallback)
        };
        let start_idx = idx_of("start", 1);
        let end_idx = idx_of("end", 2);
        let name_idx = idx_of("name", 4);
        let text_idx = idx_of("text", col_count - 1);

        let (Some(start_ms), Some(end_ms)) = (
            parse_timestamp_ms(fields[start_idx]),
            parse_timestamp_ms(fields[end_idx]),
        ) else {
            continue;
        };
        let text = clean_ass_text(fields[text_idx]);
        if text.is_empty() {
            continue;
        }
        let speaker = fields
            .get(name_idx)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        cues.push(SubtitleCue {
            index: (cues.len() as u64) + 1,
            start_ms,
            end_ms,
            speaker,
            text,
            translation: None,
        });
    }
    cues
}

/// Dispatch subtitle parser by file extension (`srt`, `vtt`, `ass`, `ssa`).
pub fn parse_subtitle_by_ext(ext: &str, input: &str) -> Option<Vec<SubtitleCue>> {
    match SubtitleFormat::from_extension(ext)? {
        SubtitleFormat::Srt | SubtitleFormat::Vtt => Some(parse_srt_or_vtt(input)),
        SubtitleFormat::Ass => Some(parse_ass(input)),
        SubtitleFormat::Txt => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cues() -> Vec<SubtitleCue> {
        vec![
            SubtitleCue {
                index: 1,
                start_ms: 1_250,
                end_ms: 3_500,
                speaker: Some("Alice".into()),
                text: "Hello\nworld!".into(),
                translation: Some("你好世界！".into()),
            },
            SubtitleCue {
                index: 2,
                start_ms: 4_000,
                end_ms: 6_100,
                speaker: None,
                text: "Second line".into(),
                translation: None,
            },
        ]
    }

    #[test]
    fn srt_all_four_export_modes() {
        let cues = sample_cues();

        let src = export_subtitles(
            &cues,
            SubtitleFormat::Srt,
            SubtitleExportMode::SourceOnly,
            None,
        );
        assert!(src.contains("00:00:01,250 --> 00:00:03,500\nHello world!\n"));
        assert!(!src.contains("你好世界"));

        let tgt = export_subtitles(
            &cues,
            SubtitleFormat::Srt,
            SubtitleExportMode::TargetOnly,
            None,
        );
        assert!(tgt.contains("00:00:01,250 --> 00:00:03,500\n你好世界！\n"));
        assert!(tgt.contains("Second line"));

        let st = export_subtitles(
            &cues,
            SubtitleFormat::Srt,
            SubtitleExportMode::SourceThenTarget,
            None,
        );
        assert!(st.contains("Hello world!\n你好世界！\n"));

        let ts = export_subtitles(
            &cues,
            SubtitleFormat::Srt,
            SubtitleExportMode::TargetThenSource,
            None,
        );
        assert!(ts.contains("你好世界！\nHello world!\n"));
    }

    #[test]
    fn ass_export_and_roundtrip_parse() {
        let cues = sample_cues();
        let ass = export_subtitles(
            &cues,
            SubtitleFormat::Ass,
            SubtitleExportMode::TargetThenSource,
            Some("Demo"),
        );
        assert!(ass.contains("[Script Info]"));
        assert!(ass.contains("[V4+ Styles]"));
        assert!(ass.contains("Dialogue: 0,0:00:01.25,0:00:03.50,Default,Alice,0,0,0,,你好世界！\\N{\\rSecondary}Hello world!"));

        let parsed = parse_ass(&ass);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].start_ms, 1_250);
        assert_eq!(parsed[0].end_ms, 3_500);
        assert_eq!(parsed[0].speaker.as_deref(), Some("Alice"));
        assert_eq!(parsed[0].text, "你好世界！\nHello world!");
    }

    #[test]
    fn vtt_and_srt_parse() {
        let vtt = "WEBVTT\n\n1\n00:00:01.500 --> 00:00:04.250\nLine one\nLine two\n";
        let parsed = parse_srt_or_vtt(vtt);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].start_ms, 1_500);
        assert_eq!(parsed[0].end_ms, 4_250);
        assert_eq!(parsed[0].text, "Line one\nLine two");
    }
}
