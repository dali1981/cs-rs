//! Market-cap values on the command line: whole dollars, or a number with a K, M, B or T suffix

const SCALES: [(char, u128); 4] = [
    ('K', 1_000),
    ('M', 1_000_000),
    ('B', 1_000_000_000),
    ('T', 1_000_000_000_000),
];

/// Parse `5000000000`, `5_000_000_000`, `10K`, `4.6M` or `2B` into whole dollars.
///
/// The arithmetic is exact: `4.6M` is 4,600,000, not the nearest float to it. A value
/// that is not a whole number of dollars (`0.0001K`) or does not fit a `u64` is an error.
pub fn parse_market_cap(input: &str) -> Result<u64, String> {
    let text = input.trim();
    let last = text
        .chars()
        .last()
        .ok_or_else(|| "a market cap cannot be empty".to_string())?;
    let (number, scale) = match SCALES
        .iter()
        .find(|(suffix, _)| *suffix == last.to_ascii_uppercase())
    {
        Some((_, scale)) => (&text[..text.len() - 1], *scale),
        None => (text, 1),
    };
    let number = number.replace('_', "");
    let (whole, fraction) = number.split_once('.').unwrap_or((number.as_str(), ""));

    let is_digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    let dangling_point = number.contains('.') && fraction.is_empty();
    if whole.is_empty() || dangling_point || !is_digits(whole) || !is_digits(fraction) {
        return Err(format!(
            "'{input}' is not a market cap: use dollars or a K, M, B or T suffix, e.g. 10K, 4.6M, 2B"
        ));
    }
    if fraction.len() > 18 {
        return Err(format!("'{input}' has too many decimal places"));
    }

    let too_large = || format!("'{input}' is larger than the largest market cap this tool holds");
    let whole: u128 = whole.parse().map_err(|_| too_large())?;
    let fraction_digits: u128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().expect("digits, at most 18 of them")
    };
    let fraction_unit = 10u128.pow(fraction.len() as u32);

    let fraction_dollars = fraction_digits * scale;
    if fraction_dollars % fraction_unit != 0 {
        return Err(format!("'{input}' is not a whole number of dollars"));
    }
    whole
        .checked_mul(scale)
        .and_then(|dollars| dollars.checked_add(fraction_dollars / fraction_unit))
        .and_then(|dollars| u64::try_from(dollars).ok())
        .ok_or_else(too_large)
}

#[cfg(test)]
mod tests {
    use super::parse_market_cap;

    #[test]
    fn plain_dollars_parse_as_before() {
        assert_eq!(parse_market_cap("5000000000"), Ok(5_000_000_000));
        assert_eq!(parse_market_cap("5_000_000_000"), Ok(5_000_000_000));
        assert_eq!(parse_market_cap("0"), Ok(0));
    }

    #[test]
    fn suffixes_scale_the_number() {
        assert_eq!(parse_market_cap("10K"), Ok(10_000));
        assert_eq!(parse_market_cap("2B"), Ok(2_000_000_000));
        assert_eq!(parse_market_cap("1T"), Ok(1_000_000_000_000));
    }

    #[test]
    fn suffix_is_case_insensitive_and_trimmed() {
        assert_eq!(parse_market_cap("10k"), Ok(10_000));
        assert_eq!(parse_market_cap(" 2b "), Ok(2_000_000_000));
    }

    #[test]
    fn decimals_are_exact() {
        assert_eq!(parse_market_cap("4.6M"), Ok(4_600_000));
        assert_eq!(parse_market_cap("1.25B"), Ok(1_250_000_000));
        assert_eq!(parse_market_cap("0.5K"), Ok(500));
        assert_eq!(parse_market_cap("2.0B"), Ok(2_000_000_000));
    }

    #[test]
    fn a_fraction_of_a_dollar_is_refused() {
        assert!(parse_market_cap("0.0001K").is_err());
        assert!(parse_market_cap("1.5").is_err());
    }

    #[test]
    fn malformed_values_are_refused() {
        for bad in [
            "", "  ", "K", "M5", "-5M", "1e9", "1.2.3M", "5X", "4.M", ".5M", "abc",
        ] {
            assert!(parse_market_cap(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn values_beyond_u64_are_refused() {
        assert!(parse_market_cap("20000000T").is_err());
        assert!(parse_market_cap("99999999999999999999999").is_err());
    }
}
