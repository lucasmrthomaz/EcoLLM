/// Fast, calibrated token estimator for code and terminal output.
///
/// Blends character-based estimation (~3.8 chars/token) with word/punctuation
/// segmentation so both dense symbols and natural-language logs are scored
/// accurately without requiring a heavyweight BPE tokenizer.
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }

    let char_count = text.chars().count();
    let char_est = (char_count as f64 / 3.8).ceil() as usize;

    let mut word_units = 0usize;
    let mut in_alnum = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            if !in_alnum {
                word_units += 1;
                in_alnum = true;
            }
        } else {
            in_alnum = false;
            if !ch.is_whitespace() {
                word_units += 1;
            }
        }
    }

    // Blend 60% char-based and 40% structural token-unit count, floored at 1.
    let blended = ((char_est as f64 * 0.6) + (word_units as f64 * 0.4)).round() as usize;
    blended.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_zero() {
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn estimates_reasonable_token_counts() {
        let short = "hello world";
        let est = estimate_tokens(short);
        assert!((2..=5).contains(&est), "unexpected estimate: {est}");

        let code = "fn main() { println!(\"hello, world!\"); }";
        let code_est = estimate_tokens(code);
        assert!((8..=20).contains(&code_est), "unexpected code estimate: {code_est}");
    }
}
