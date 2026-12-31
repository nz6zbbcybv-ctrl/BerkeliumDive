//! Catches details nobody gave.

/// The first address or long number in `text` that `known` does not contain.
/// Models fill gaps with believable details. These are the ones that matter.
pub fn invented(text: &str, known: &str) -> Option<String> {
    let known_lower = known.to_lowercase();
    let known_digits: String = known.chars().filter(char::is_ascii_digit).collect();
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .find(|w| {
            let address = w.contains('@') || w.contains("://");
            let digits: String = w.chars().filter(char::is_ascii_digit).collect();
            (address && !known_lower.contains(&w.to_lowercase())) || (digits.len() >= 6 && !known_digits.contains(&digits))
        })
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_made_up_details() {
        let known = "Email Dana@Example.com, or call 98765 43210";
        assert_eq!(invented("dana@example.com", known), None);
        assert_eq!(invented("Call 9876543210 at 5", known), None);
        assert_eq!(invented("To: sam@example.com", known).as_deref(), Some("sam@example.com"));
        assert_eq!(invented("Call 5550123456", known).as_deref(), Some("5550123456"));
    }
}
