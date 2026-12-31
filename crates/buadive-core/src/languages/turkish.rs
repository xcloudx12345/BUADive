//! Turkish command phrases, mapped onto the English ones the local matchers already know.
//!
//! Turkish shares the Latin alphabet with English, so only a complete known phrase matches and
//! arbitrary dictation reaches the model unchanged.

fn fold(text: &str) -> String {
    text.trim()
        .trim_end_matches(['.', '!', '?'])
        .replace('\u{130}', "i")
        .to_lowercase()
}

/// Match complete Turkish commands only, preserving arbitrary dictation.
pub fn command(text: &str) -> Option<String> {
    let folded = fold(text);
    Some(match folded.as_str() {
        "dur" | "durdur" | "iptal et" => "stop",
        "devam et" => "resume",
        "a\u{15f}a\u{11f}\u{131} kayd\u{131}r" => "scroll down",
        "yukar\u{131} kayd\u{131}r" => "scroll up",
        "geri git" => "go back",
        "yeni sekme a\u{e7}" => "open a new tab",
        "hesap makinesini a\u{e7}" => "open calculator",
        _ => return None,
    }.into())
}

/// The command. Turkish has no partial openings yet.
pub fn interpret(raw: &str) -> Option<String> {
    command(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::to_english;

    #[test]
    fn turkish_commands_preserve_dictated_phrases() {
        assert_eq!(to_english("Durdur!").as_deref(), Some("stop"));
        assert_eq!(to_english("Yeni sekme a\u{e7}.").as_deref(), Some("open a new tab"));
        assert!(command("dur yaz").is_none());
    }
}
