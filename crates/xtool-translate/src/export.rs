//! Export translation projects as single files (SRT / VTT / ASS / TXT) or ZIP archives.

use std::io::{Cursor, Write};
use std::path::Path;

use xtool_core::subtitle_format::{SubtitleExportMode, SubtitleFormat, export_subtitles};
use zip::write::SimpleFileOptions;

use crate::manager::TranslateError;
use crate::model::{Project, ProjectKind};

pub struct ExportArtifact {
    pub filename: String,
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
}

fn stem_of(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "export".to_string())
}

fn export_single_text_file(project: &Project, file: &str, mode: SubtitleExportMode) -> String {
    let sources = project.source_items.get(file);
    let ignores = project.ignore_items.get(file);
    let successes = project.success_items.get(file);

    let max_line = [
        sources
            .and_then(|m| m.keys().next_back().copied())
            .unwrap_or(0),
        ignores
            .and_then(|m| m.keys().next_back().copied())
            .unwrap_or(0),
    ]
    .into_iter()
    .max()
    .unwrap_or(0);

    let mut out = String::new();
    for line_no in 1..=max_line {
        if let Some(raw_empty) = ignores.and_then(|m| m.get(&line_no)) {
            out.push_str(raw_empty);
            out.push('\n');
            continue;
        }
        let Some(src) = sources.and_then(|m| m.get(&line_no)) else {
            continue;
        };
        let tgt = successes
            .and_then(|m| m.get(&line_no))
            .map(|s| s.target.as_str());
        match mode {
            SubtitleExportMode::SourceOnly => {
                out.push_str(src);
                out.push('\n');
            }
            SubtitleExportMode::TargetOnly => {
                out.push_str(tgt.unwrap_or(src));
                out.push('\n');
            }
            SubtitleExportMode::SourceThenTarget => {
                out.push_str(src);
                out.push('\n');
                if let Some(t) = tgt {
                    out.push_str(t);
                    out.push('\n');
                }
            }
            SubtitleExportMode::TargetThenSource => {
                if let Some(t) = tgt {
                    out.push_str(t);
                    out.push('\n');
                }
                out.push_str(src);
                out.push('\n');
            }
        }
    }
    out
}

pub fn build_export_artifact(
    project: &Project,
    format: SubtitleFormat,
    mode: SubtitleExportMode,
) -> Result<ExportArtifact, TranslateError> {
    let files: Vec<&String> = project.info.files.iter().collect();
    if files.is_empty() {
        return Err(TranslateError::BadInput(
            "project has no files to export".into(),
        ));
    }

    if files.len() == 1 {
        let file = files[0];
        if project.info.kind == ProjectKind::Subtitle {
            let cues = project.to_subtitle_cues(file);
            let text = export_subtitles(&cues, format, mode, Some(&project.info.name));
            return Ok(ExportArtifact {
                filename: format!("{}.{}", stem_of(&project.info.name), format.extension()),
                content_type: format.content_type(),
                bytes: text.into_bytes(),
            });
        } else {
            let text = export_single_text_file(project, file, mode);
            return Ok(ExportArtifact {
                filename: format!("{}.translated.txt", stem_of(file)),
                content_type: "text/plain; charset=utf-8",
                bytes: text.into_bytes(),
            });
        }
    }

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for file in files {
            let (entry_name, content) = if project.info.kind == ProjectKind::Subtitle {
                let cues = project.to_subtitle_cues(file);
                let text = export_subtitles(&cues, format, mode, Some(file));
                (format!("{}.{}", stem_of(file), format.extension()), text)
            } else {
                (
                    format!("{file}.translated.txt"),
                    export_single_text_file(project, file, mode),
                )
            };
            zip.start_file(entry_name, opts)
                .map_err(|e| TranslateError::Zip(e.to_string()))?;
            zip.write_all(content.as_bytes())
                .map_err(|e| TranslateError::Zip(e.to_string()))?;
        }
        zip.finish()
            .map_err(|e| TranslateError::Zip(e.to_string()))?;
    }
    Ok(ExportArtifact {
        filename: format!("{}.zip", stem_of(&project.info.name)),
        content_type: "application/zip",
        bytes: buf.into_inner(),
    })
}
