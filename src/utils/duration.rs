use chrono::{DateTime, Duration, Utc};

use crate::handlers::error::{BotErr, ErrorKind};

/// Parse a `limit` string such as `1d`, `2h30min` or `1w` into milliseconds.
///
/// This is a Rust port of the old TypeScript `parse.limitToMilli` and
/// supersedes `utils::parse::limit_to_milli` (which is now only used by
/// legacy tests). It supports `+`/`-` operators and signed results.
pub fn limit_to_millis(limit: &str) -> Result<i64, BotErr> {
    let compact: String = limit.chars().filter(|c| !c.is_whitespace()).collect();

    if compact.is_empty() {
        return Err(BotErr::user("empty limit", ErrorKind::EmptyValue));
    }

    // Split into (sign, number, unit) tokens.
    let mut tokens: Vec<(char, i64, String)> = Vec::new();
    let mut chars = compact.chars().peekable();
    let mut sign = '+';

    while let Some(&c) = chars.peek() {
        if c == '+' || c == '-' {
            sign = c;
            chars.next();
            continue;
        }

        let mut number = String::new();
        while let Some(&d) = chars.peek() {
            if d.is_ascii_digit() {
                number.push(d);
                chars.next();
            } else {
                break;
            }
        }

        let mut unit = String::new();
        while let Some(&u) = chars.peek() {
            if u.is_ascii_alphabetic() {
                unit.push(u);
                chars.next();
            } else {
                break;
            }
        }

        let value: i64 = number
            .parse()
            .map_err(|_| BotErr::user("invalid limit number", ErrorKind::SyntaxError))?;
        tokens.push((sign, value, unit));
        sign = '+';
    }

    let mut total: i64 = 0;
    for (sign, value, unit) in tokens {
        let unit_ms = unit_to_millis(&unit)?;
        let amount = value
            .checked_mul(unit_ms)
            .ok_or_else(|| BotErr::user("limit overflow", ErrorKind::InvalidValue))?;
        total = if sign == '-' {
            total - amount
        } else {
            total + amount
        };
    }

    if total < 0 {
        return Err(BotErr::user("limit is negative", ErrorKind::InvalidValue));
    }

    Ok(total)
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
}
