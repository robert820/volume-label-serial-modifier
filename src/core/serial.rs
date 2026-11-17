//! Serial number parsing/formatting shared by the CLI and the GUI.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radix {
    Hex,
    Dec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SerialParseError {
    Empty,
    /// A character that is not valid for the selected radix (including a `d:` prefix in hex mode).
    InvalidChar,
    /// Hex input must be exactly 8 digits, optionally written `XXXX-XXXX`.
    HexLength,
    /// Decimal value does not fit in an unsigned 32-bit integer.
    OutOfRange,
}

/// Parses `input` strictly in the given radix; the length of the input never changes the radix.
/// Decimal mode tolerates an optional `d:` prefix.
pub fn parse_in(input: &str, radix: Radix) -> Result<u32, SerialParseError> {
    let v = input.trim();
    if v.is_empty() {
        return Err(SerialParseError::Empty);
    }
    match radix {
        Radix::Hex => {
            let digits: String = if v.len() == 9 && v.as_bytes()[4] == b'-' {
                format!("{}{}", &v[..4], &v[5..])
            } else {
                v.to_owned()
            };
            if !digits.is_ascii() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(SerialParseError::InvalidChar);
            }
            if digits.len() != 8 {
                return Err(SerialParseError::HexLength);
            }
            u32::from_str_radix(&digits, 16).map_err(|_| SerialParseError::HexLength)
        }
        Radix::Dec => {
            let dec = v
                .strip_prefix("d:")
                .or_else(|| v.strip_prefix("D:"))
                .unwrap_or(v)
                .trim();
            if dec.is_empty() {
                return Err(SerialParseError::Empty);
            }
            if !dec.bytes().all(|b| b.is_ascii_digit()) {
                return Err(SerialParseError::InvalidChar);
            }
            dec.parse::<u32>().map_err(|_| SerialParseError::OutOfRange)
        }
    }
}

/// CLI rule: a `d:` prefix selects decimal, everything else is hexadecimal.
pub fn parse_cli(input: &str) -> Result<u32, SerialParseError> {
    let v = input.trim();
    if v.starts_with("d:") || v.starts_with("D:") {
        parse_in(v, Radix::Dec)
    } else {
        parse_in(v, Radix::Hex)
    }
}

pub fn format_hex(serial: u32) -> String {
    format!("{:04X}-{:04X}", serial >> 16, serial & 0xffff)
}
pub fn format_dec(serial: u32) -> String {
    serial.to_string()
}
pub fn format_in(serial: u32, radix: Radix) -> String {
    match radix {
        Radix::Hex => format_hex(serial),
        Radix::Dec => format_dec(serial),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_forms() {
        assert_eq!(parse_in("12345678", Radix::Hex), Ok(0x12345678));
        assert_eq!(parse_in(" abcd-1234 ", Radix::Hex), Ok(0xABCD1234));
        assert_eq!(
            parse_in("1234567", Radix::Hex),
            Err(SerialParseError::HexLength)
        );
        assert_eq!(
            parse_in("123456789", Radix::Hex),
            Err(SerialParseError::HexLength)
        );
        assert_eq!(
            parse_in("1234-56789", Radix::Hex),
            Err(SerialParseError::InvalidChar)
        );
        assert_eq!(
            parse_in("d:123", Radix::Hex),
            Err(SerialParseError::InvalidChar)
        );
        assert_eq!(parse_in("", Radix::Hex), Err(SerialParseError::Empty));
        assert_eq!(
            parse_in("１２３４５６７８", Radix::Hex),
            Err(SerialParseError::InvalidChar)
        );
    }
    #[test]
    fn dec_forms_and_bounds() {
        assert_eq!(parse_in("305419896", Radix::Dec), Ok(0x12345678));
        assert_eq!(parse_in("d:305419896", Radix::Dec), Ok(0x12345678));
        assert_eq!(parse_in("0", Radix::Dec), Ok(0));
        assert_eq!(parse_in("4294967295", Radix::Dec), Ok(u32::MAX));
        assert_eq!(
            parse_in("4294967296", Radix::Dec),
            Err(SerialParseError::OutOfRange)
        );
        assert_eq!(
            parse_in("-1", Radix::Dec),
            Err(SerialParseError::InvalidChar)
        );
        assert_eq!(
            parse_in("+5", Radix::Dec),
            Err(SerialParseError::InvalidChar)
        );
        assert_eq!(
            parse_in("12ab", Radix::Dec),
            Err(SerialParseError::InvalidChar)
        );
        assert_eq!(parse_in("d:", Radix::Dec), Err(SerialParseError::Empty));
        assert_eq!(
            parse_in("1 2", Radix::Dec),
            Err(SerialParseError::InvalidChar)
        );
    }
    #[test]
    fn same_digits_differ_by_radix() {
        assert_ne!(
            parse_in("12345678", Radix::Hex),
            parse_in("12345678", Radix::Dec)
        );
    }
    #[test]
    fn cli_prefix_selects_decimal_only() {
        assert_eq!(parse_cli("12345678"), Ok(0x12345678));
        assert_eq!(parse_cli("1234-5678"), Ok(0x12345678));
        assert_eq!(parse_cli("d:305419896"), Ok(0x12345678));
        assert!(parse_cli("305419896").is_err());
    }
    #[test]
    fn formatting_round_trips() {
        for v in [0u32, 1, 0x12345678, u32::MAX] {
            assert_eq!(parse_in(&format_hex(v), Radix::Hex), Ok(v));
            assert_eq!(parse_in(&format_dec(v), Radix::Dec), Ok(v));
        }
        assert_eq!(format_hex(0x00AB0001), "00AB-0001");
    }
}
