//! Amounts of money: whole cents in the app, and text elsewhere.

/// Reads `4`, `4.5`, `4,50`, `-4.50` or `+4.50` as cents.
pub fn parse_amount(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (whole, fraction) = digits.split_once(['.', ',']).unwrap_or((digits, "0"));
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !is_number(whole) || !is_number(fraction) || whole.len() > 12 || fraction.len() > 2 {
        return None;
    }
    let cents = whole.parse::<i64>().ok()? * 100 + format!("{fraction:0<2}").parse::<i64>().ok()?;
    Some(if text.starts_with('-') { -cents } else { cents })
}

/// `-1600.00`, for files and for editing.
pub fn plain_amount(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{}.{:02}", cents / 100, cents % 100)
}

/// `1,600.00`, without a sign, for the screen.
pub fn display_amount(cents: i64) -> String {
    let plain = plain_amount(cents.saturating_abs());
    let whole = plain.len() - 3;
    let mut text = String::new();
    for (index, character) in plain.char_indices() {
        if index > 0 && index < whole && (whole - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(character);
    }
    text
}

/// `1,600`, without the cents if there are none.
pub fn short_amount(cents: i64) -> String {
    display_amount(cents).replace(".00", "")
}

/// `+1,600.00` or `-4.50`.
pub fn signed_amount(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "+" };
    format!("{sign}{}", display_amount(cents))
}

/// How much is left of a budget, or how far it is exceeded.
pub fn left_text(limit: i64, spent: i64) -> String {
    let left = limit - spent;
    let word = if left < 0 { "over" } else { "left" };
    format!("{} {word}", display_amount(left))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        for (text, cents) in [
            ("4", 400),
            ("4.5", 450),
            ("4,50", 450),
            ("-0.05", -5),
            ("+1600.00", 160_000),
        ] {
            assert_eq!(parse_amount(text), Some(cents), "{text}");
        }
        for text in [
            "", "-", ".5", "4.", "1,600", "1,600.00", "4.505", "--4", "4€", "1e3",
        ] {
            assert_eq!(parse_amount(text), None, "{text}");
        }
        assert_eq!(plain_amount(-5), "-0.05");
        assert_eq!(display_amount(160_000), "1,600.00");
        assert_eq!(display_amount(-123_456_789), "1,234,567.89");
        assert_eq!(display_amount(99_999), "999.99");
    }
}
