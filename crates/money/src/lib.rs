//! Amounts are positive integer minor units, never floats.
pub const MAX_MINOR: i64 = 1_000_000_000_000;

pub fn parse_amount(input: &str) -> Option<i64> {
    if input.is_empty() || input.len() > 13 || !input.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: i64 = input.parse().ok()?;
    (1..=MAX_MINOR).contains(&n).then_some(n)
}

pub fn valid_username(input: &str) -> bool {
    (3..=32).contains(&input.len())
        && input.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds() {
        for bad in ["", "0", "-1", "+1", "1.5", "1e3", " 1", "1000000000001", "999999999999999999999"] {
            assert_eq!(parse_amount(bad), None);
        }
        assert_eq!(parse_amount("1"), Some(1));
        assert_eq!(parse_amount("1000000000000"), Some(MAX_MINOR));
    }
    #[test]
    fn names() {
        assert!(valid_username("test_123"));
        assert!(!valid_username("Test"));
        assert!(!valid_username("a b"));
    }
}

/// One base lot = 100 minor units; price is quote minor units per lot.
pub fn fx_reserve(side: &str, price: i64, lots: i64) -> Option<i64> {
    if !(1..=100_000_000).contains(&price) || !(1..=1_000_000).contains(&lots)
        || price.checked_mul(lots)? > MAX_MINOR { return None; }
    match side { "buy" => price.checked_mul(lots), "sell" => 100_i64.checked_mul(lots), _ => None }
}
#[cfg(test)]
mod fx_tests {
    use super::*;
    #[test]
    fn collateral() {
        assert_eq!(fx_reserve("buy",205,10),Some(2050));
        assert_eq!(fx_reserve("sell",205,10),Some(1000));
        assert_eq!(fx_reserve("buy",100_000_000,1_000_000),None);
        assert_eq!(fx_reserve("sell",0,10),None);
        assert_eq!(fx_reserve("other",100,1),None);
    }
}

/// Simple fixed-term interest in minor units; floor, ACT/365 fixed.
/// Same formula as retail_open (numeric in PostgreSQL), no binary floats.
pub fn term_interest(principal: i64, annual_bps: u32, days: u32) -> Option<i64> {
    if !(1..=MAX_MINOR).contains(&principal) || annual_bps > 10_000 || !(1..=365).contains(&days) { return None; }
    let n = i128::from(principal) * i128::from(annual_bps) * i128::from(days) / 3_650_000;
    i64::try_from(n).ok()
}
#[cfg(test)]
mod retail_tests {
    use super::*;
    #[test]
    fn interest_floor_and_bounds() {
        assert_eq!(term_interest(10_000,400,30),Some(32));
        assert_eq!(term_interest(10_000,1200,30),Some(98));
        assert_eq!(term_interest(10_000,600,90),Some(147));
        assert_eq!(term_interest(MAX_MINOR,10_000,365),Some(MAX_MINOR));
        assert_eq!(term_interest(0,400,30),None);
        assert_eq!(term_interest(100,400,0),None);
        assert_eq!(term_interest(100,10_001,30),None);
    }
}
