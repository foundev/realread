//! Language detection module.

/// A detected language result.
#[derive(Debug, Clone)]
pub struct DetectedLanguage {
    /// ISO 639-3 language code
    pub code: &'static str,
    /// Human-readable language name
    pub name: &'static str,
    /// Confidence (0.0 – 1.0)
    pub confidence: f64,
}

/// Detect the language of a text sample.
pub fn detect_language(text: &str) -> Option<DetectedLanguage> {
    if text.trim().is_empty() {
        return None;
    }
    let info = whatlang::detect(text)?;
    let lang = info.lang();
    let confidence = info.confidence();
    Some(DetectedLanguage {
        code: lang.code(),
        name: lang.eng_name(),
        confidence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_english() {
        let result = detect_language("Hello, how are you today? I hope everything is going well.");
        assert!(result.is_some());
        let d = result.unwrap();
        assert_eq!(d.code, "eng");
    }

    #[test]
    fn test_detect_chinese() {
        let result = detect_language("你好，今天天气真不错。我们去公园散步吧。");
        assert!(result.is_some());
        let d = result.unwrap();
        assert_eq!(d.code, "cmn");
    }

    #[test]
    fn test_detect_japanese() {
        let result = detect_language("今日はとても良い天気ですね。散歩に行きましょう。");
        assert!(result.is_some());
        let d = result.unwrap();
        assert_eq!(d.code, "jpn");
    }

    #[test]
    fn test_empty_text() {
        assert!(detect_language("").is_none());
        assert!(detect_language("   ").is_none());
    }
}
