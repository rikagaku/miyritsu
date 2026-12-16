use chrono::{DateTime, Duration, Utc};

use crate::handlers::error::{BotErr, ErrorKind};

/// Parse a `limit` string such as `1d`, `2h30min` or `1w` into milliseconds.
///
/// This replaces the old TypeScript `parse.limitToMilli`. It supports
/// `+`/`-` operators and signed results.
pub fn limit_to_millis(limit: &str) -> Result<i64, BotErr> {
    let compact: String = limit.chars().filter(|c| !c.is_whitespace()).collect();

    if compact.is_empty() {
        return Err(BotErr::user("empty limit", ErrorKind::EmptyValue));
    }

    let tokens = tokenize(&compact)?;
    let total = tokens.into_iter().try_fold(0i64, apply)?;

    if total < 0 {
        return Err(BotErr::user("limit is negative", ErrorKind::InvalidValue));
    }

    Ok(total)
}

/// One `(sign, number, unit)` piece of a limit expression.
type Token = (char, i64, String);

/// Split `1h+30min` into its signed tokens.
fn tokenize(compact: &str) -> Result<Vec<Token>, BotErr> {
    let mut tokens = Vec::new();
    let mut chars = compact.chars().peekable();
    let mut sign = '+';

    while let Some(&c) = chars.peek() {
        if c == '+' || c == '-' {
            sign = c;
            chars.next();
            continue;
        }

        let number = take_while(&mut chars, |ch| ch.is_ascii_digit());
        let unit = take_while(&mut chars, |ch| ch.is_ascii_alphabetic());

        let value: i64 = number
            .parse()
            .map_err(|_| BotErr::user("invalid limit number", ErrorKind::SyntaxError))?;
        tokens.push((sign, value, unit));
        sign = '+';
    }

    Ok(tokens)
}

/// Consume the leading characters matching `pred`.
fn take_while(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    pred: impl Fn(char) -> bool,
) -> String {
    let mut taken = String::new();
    while let Some(&ch) = chars.peek() {
        if !pred(ch) {
            break;
        }
        taken.push(ch);
        chars.next();
    }
    taken
}

/// Apply one token to the running total.
fn apply(total: i64, (sign, value, unit): Token) -> Result<i64, BotErr> {
    let amount = value
        .checked_mul(unit_to_millis(&unit)?)
        .ok_or_else(|| BotErr::user("limit overflow", ErrorKind::InvalidValue))?;

    Ok(if sign == '-' {
        total - amount
    } else {
        total + amount
    })
}

fn unit_to_millis(unit: &str) -> Result<i64, BotErr> {
    let ms = match unit {
        "s" => 1_000,
        "min" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        "w" => 604_800_000,
        "m" => 2_592_000_000,
        "y" => 31_536_000_000,
        _ => {
            return Err(BotErr::user(
                format!("unknown unit `{unit}`"),
                ErrorKind::SyntaxError,
            ))
        }
    };
    Ok(ms)
}

/// Compute the expiration timestamp for a punishment created at `created_at`.
pub fn expiration(created_at: DateTime<Utc>, limit: &str) -> Result<DateTime<Utc>, BotErr> {
    let millis = limit_to_millis(limit)?;
    created_at
        .checked_add_signed(Duration::milliseconds(millis))
        .ok_or_else(|| BotErr::user("limit overflows the date range", ErrorKind::InvalidValue))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    #[test]
    fn parses_single_units() {
        assert_eq!(limit_to_millis("1s").unwrap(), 1_000);
        assert_eq!(limit_to_millis("1min").unwrap(), 60_000);
        assert_eq!(limit_to_millis("1h").unwrap(), 3_600_000);
        assert_eq!(limit_to_millis("1d").unwrap(), 86_400_000);
        assert_eq!(limit_to_millis("1w").unwrap(), 604_800_000);
    }

    #[test]
    fn parses_sums_and_differences() {
        assert_eq!(limit_to_millis("1h+30min").unwrap(), 5_400_000);
        assert_eq!(limit_to_millis("1d-2h").unwrap(), 79_200_000);
        assert_eq!(limit_to_millis("1h + 30min").unwrap(), 5_400_000);
    }

    #[test]
    fn rejects_negative_unknown_and_empty() {
        assert!(limit_to_millis("1h-2h").is_err());
        assert!(limit_to_millis("1x").is_err());
        assert!(limit_to_millis("").is_err());
    }

    #[test]
    fn zero_total_is_allowed() {
        // The boundary is `< 0`, so exactly zero is valid.
        assert_eq!(limit_to_millis("1min-1min").unwrap(), 0);
        assert_eq!(limit_to_millis("0s").unwrap(), 0);
    }
}
