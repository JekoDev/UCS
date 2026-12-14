pub mod python;
pub mod javascript;
pub mod rust;
pub mod split_support;

/// Formats a finite binary64 value as the compiler's canonical shortest
/// decimal representation that round-trips to the same value.
pub fn format_float_literal(value: f64) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let bits = value.to_bits();

    let mut scientific = None;
    for precision in 0..=16 {
        let candidate = format!("{value:.precision$e}", precision = precision);
        if candidate.parse::<f64>().is_ok_and(|parsed| parsed.to_bits() == bits) {
            scientific = Some(candidate);
            break;
        }
    }
    let scientific = scientific.expect("17 significant digits round-trip a finite binary64 value");
    Some(normalize_scientific_float(&scientific))
}

pub(crate) fn float_literal(bits: u64) -> String {
    format_float_literal(f64::from_bits(bits)).expect("UC Float values are finite")
}

fn normalize_scientific_float(scientific: &str) -> String {
    let (mantissa, exponent_text) = scientific.split_once('e').expect("scientific float has an exponent");
    let exponent = exponent_text.parse::<i32>().expect("scientific float exponent is an integer");
    let negative = mantissa.starts_with('-');
    let unsigned_mantissa = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let mut digits = unsigned_mantissa.replace('.', "");
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }

    let mut result = String::new();
    if negative {
        result.push('-');
    }
    if (-6..21).contains(&exponent) {
        let decimal_position = 1 + exponent;
        if decimal_position <= 0 {
            result.push_str("0.");
            result.push_str(&"0".repeat((-decimal_position) as usize));
            result.push_str(&digits);
        } else if decimal_position as usize >= digits.len() {
            result.push_str(&digits);
            result.push_str(&"0".repeat(decimal_position as usize - digits.len()));
        } else {
            let split = decimal_position as usize;
            result.push_str(&digits[..split]);
            result.push('.');
            result.push_str(&digits[split..]);
        }
    } else {
        result.push(digits.as_bytes()[0] as char);
        if digits.len() > 1 {
            result.push('.');
            result.push_str(&digits[1..]);
        }
        result.push('e');
        if exponent >= 0 {
            result.push('+');
        }
        result.push_str(&exponent.to_string());
    }
    result
}
