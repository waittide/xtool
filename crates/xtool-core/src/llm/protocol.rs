//! Numbered-segment prompt construction and JSON reply parsing shared by all API styles.

use std::collections::BTreeMap;

use crate::language::Language;
use crate::llm::LlmError;

const FORMAT_INSTRUCTION: &str = "\
逐条翻译输入 JSON 对象中的每个编号段：键为编号，值为原文。
输出必须满足：
- 输出一个 JSON 对象，键与输入完全一致，值为对应编号的译文；
- 只输出 JSON 本身，不要 Markdown 代码块、解释或任何额外内容。";

const SUBTITLE_HINT: &str =
    "输入内容为视频/音频字幕，请保持译文口语自然、简洁紧凑，适合单行屏幕阅读。";

pub fn build_system(source: Language, target: Language, subtitle_mode: bool) -> String {
    if subtitle_mode {
        format!(
            "把以下字幕从{source}翻译成{target}，只输出译文。\n{SUBTITLE_HINT}\n\n{FORMAT_INSTRUCTION}"
        )
    } else {
        format!("把以下文本从{source}翻译成{target}，只输出译文。\n\n{FORMAT_INSTRUCTION}")
    }
}

pub fn build_user(segments: &BTreeMap<u64, String>) -> String {
    serde_json::to_string(segments).expect("BTreeMap<u64, String> serialization cannot fail")
}

pub fn parse_reply(
    segments: &BTreeMap<u64, String>,
    reply: &str,
) -> Result<BTreeMap<u64, String>, LlmError> {
    let json = extract_json(reply);
    let snippet: String = json.chars().take(500).collect();
    let mut out: BTreeMap<u64, String> = serde_json::from_str(json)
        .map_err(|e| LlmError::Parse(format!("reply is not valid JSON: {e}: {snippet}")))?;

    out.retain(|id, _| segments.contains_key(id));
    if out.is_empty() {
        return Err(LlmError::Parse(format!(
            "no matching segment ids in reply: {reply:?}"
        )));
    }
    if out.len() < segments.len() {
        tracing::warn!(
            got = out.len(),
            want = segments.len(),
            "partial translation reply"
        );
    }
    Ok(out)
}

fn extract_json(reply: &str) -> &str {
    let Some(start) = reply.find('{') else {
        return reply;
    };
    let end = reply.rfind('}').map(|e| e + 1).unwrap_or(reply.len());
    &reply[start..end]
}

pub fn estimate_max_tokens(segments: &BTreeMap<u64, String>) -> u32 {
    let chars: u64 = segments.values().map(|s| s.chars().count() as u64).sum();
    (chars * 2).clamp(1024, 65_536) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_and_partial_json() {
        let input = BTreeMap::from([(1, "hello".into()), (2, "world".into())]);
        let reply = "Here you go:\n```json\n{\"1\":\"你好\",\"99\":\"extra\"}\n```";
        let out = parse_reply(&input, reply).unwrap();
        assert_eq!(out, BTreeMap::from([(1, "你好".into())]));
    }

    #[test]
    fn subtitle_mode_adds_hint() {
        let sys = build_system(Language::En, Language::ZhHans, true);
        assert!(sys.contains("字幕"));
    }
}
