use crate::error::{LxgError, LxgResult};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::ops::{Add, Neg, Sub};

/// Exact fixed-point decimal with 6 fractional digits (10^-6 scale).
/// All core accounting, quantity, and conservation arithmetic uses exact i128
/// with half-up rounding, avoiding IEEE-754 drift.
pub const SCALE: i128 = 1_000_000;
pub const SCALE_DIGITS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Fixed(pub i128);

impl Fixed {
    pub const ZERO: Fixed = Fixed(0);
    pub const ONE: Fixed = Fixed(SCALE);
    pub const HUNDRED: Fixed = Fixed(100 * SCALE);
    pub const THOUSAND: Fixed = Fixed(1000 * SCALE);

    pub fn from_int(v: i64) -> Self {
        Self((v as i128) * SCALE)
    }

    pub fn from_scaled(raw: i128) -> Self {
        Self(raw)
    }

    pub fn raw(self) -> i128 {
        self.0
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }

    pub fn max(self, other: Self) -> Self {
        if self.0 >= other.0 { self } else { other }
    }

    pub fn min(self, other: Self) -> Self {
        if self.0 <= other.0 { self } else { other }
    }

    pub fn checked_add(self, rhs: Self) -> LxgResult<Self> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or_else(|| LxgError::new("fixed-point addition overflow"))
    }

    pub fn checked_sub(self, rhs: Self) -> LxgResult<Self> {
        self.0
            .checked_sub(rhs.0)
            .map(Self)
            .ok_or_else(|| LxgError::new("fixed-point subtraction overflow"))
    }

    pub fn checked_mul(self, rhs: Self) -> LxgResult<Self> {
        let prod = self
            .0
            .checked_mul(rhs.0)
            .ok_or_else(|| LxgError::new("fixed-point multiplication overflow"))?;
        Ok(Self(div_round_half_up(prod, SCALE)))
    }

    pub fn checked_div(self, rhs: Self) -> LxgResult<Self> {
        if rhs.0 == 0 {
            return Err(LxgError::new("division by zero"));
        }
        let num = self
            .0
            .checked_mul(SCALE)
            .ok_or_else(|| LxgError::new("fixed-point division overflow"))?;
        Ok(Self(div_round_half_up(num, rhs.0)))
    }

    pub fn round_dp(self, dp: u32) -> Self {
        if dp >= SCALE_DIGITS as u32 {
            return self;
        }
        let factor = 10_i128.pow(SCALE_DIGITS as u32 - dp);
        let q = div_round_half_up(self.0, factor);
        Self(q * factor)
    }

    pub fn ceil_to_multiple(self, multiple: Self) -> LxgResult<Self> {
        if multiple.0 <= 0 {
            return Err(LxgError::new("lot_multiple must be strictly positive"));
        }
        if self.0 <= 0 {
            return Ok(Self::ZERO);
        }
        let rem = self.0 % multiple.0;
        if rem == 0 {
            Ok(self)
        } else {
            self.0
                .checked_add(multiple.0 - rem)
                .map(Self)
                .ok_or_else(|| LxgError::new("ceil_to_multiple overflow"))
        }
    }

    pub fn parse_str(s: &str) -> LxgResult<Self> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(LxgError::new("empty decimal string"));
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "nan" || lower == "inf" || lower == "-inf" || lower == "+inf" || lower == "infinity" {
            return Err(LxgError::new(format!("invalid non-finite number: {}", trimmed)));
        }

        let (neg, rest) = if let Some(r) = trimmed.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = trimmed.strip_prefix('+') {
            (false, r)
        } else {
            (false, trimmed)
        };

        let (mantissa, exp): (&str, i32) = if let Some(pos) = rest.find(['e', 'E']) {
            let (m, e_part) = rest.split_at(pos);
            let e_str = &e_part[1..];
            let e_val: i32 = e_str
                .parse()
                .map_err(|_| LxgError::new(format!("invalid exponent in decimal '{}'", trimmed)))?;
            (m, e_val)
        } else {
            (rest, 0)
        };

        let (int_part, frac_part) = if let Some(dot) = mantissa.find('.') {
            let (i, f) = mantissa.split_at(dot);
            (i, &f[1..])
        } else {
            (mantissa, "")
        };

        if int_part.is_empty() && frac_part.is_empty() {
            return Err(LxgError::new(format!("invalid decimal '{}'", trimmed)));
        }
        if !int_part.chars().all(|c| c.is_ascii_digit())
            || !frac_part.chars().all(|c| c.is_ascii_digit())
        {
            return Err(LxgError::new(format!("invalid digits in decimal '{}'", trimmed)));
        }

        let digits = format!("{}{}", int_part, frac_part);
        let net_exp: i32 = exp - (frac_part.len() as i32) + (SCALE_DIGITS as i32);

        let raw_abs: i128 = if net_exp >= 0 {
            let mut val: i128 = 0;
            for ch in digits.chars() {
                let d = (ch as u8 - b'0') as i128;
                val = val
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(d))
                    .ok_or_else(|| LxgError::new(format!("decimal overflow '{}'", trimmed)))?;
            }
            let mut mul = 1_i128;
            for _ in 0..net_exp {
                mul = mul
                    .checked_mul(10)
                    .ok_or_else(|| LxgError::new(format!("decimal scale overflow '{}'", trimmed)))?;
            }
            val.checked_mul(mul)
                .ok_or_else(|| LxgError::new(format!("decimal overflow '{}'", trimmed)))?
        } else {
            let drop = (-net_exp) as usize;
            if drop >= digits.len() {
                let lead = if drop == digits.len() {
                    digits.chars().next().map(|c| c as u8 - b'0').unwrap_or(0)
                } else {
                    0
                };
                if lead >= 5 { 1 } else { 0 }
            } else {
                let keep = digits.len() - drop;
                let kept = &digits[..keep];
                let dropped_first = digits.as_bytes()[keep] - b'0';
                let mut val: i128 = 0;
                for ch in kept.chars() {
                    let d = (ch as u8 - b'0') as i128;
                    val = val
                        .checked_mul(10)
                        .and_then(|v| v.checked_add(d))
                        .ok_or_else(|| LxgError::new(format!("decimal overflow '{}'", trimmed)))?;
                }
                if dropped_first >= 5 {
                    val = val
                        .checked_add(1)
                        .ok_or_else(|| LxgError::new(format!("decimal rounding overflow '{}'", trimmed)))?;
                }
                val
            }
        };

        let signed = if neg { -raw_abs } else { raw_abs };
        Ok(Self(signed))
    }

    pub fn from_f64_checked(v: f64) -> LxgResult<Self> {
        if !v.is_finite() {
            return Err(LxgError::new("non-finite floating-point value"));
        }
        let s = format!("{:.6}", v);
        Self::parse_str(&s)
    }

    pub fn to_decimal_string(self) -> String {
        let neg = self.0 < 0;
        let abs = self.0.unsigned_abs();
        let scale_u = SCALE as u128;
        let int_part = abs / scale_u;
        let frac_part = abs % scale_u;
        if frac_part == 0 {
            if neg && int_part > 0 {
                format!("-{}", int_part)
            } else {
                format!("{}", int_part)
            }
        } else {
            let frac_str = format!("{:06}", frac_part);
            let trimmed = frac_str.trim_end_matches('0');
            if neg {
                format!("-{}.{}", int_part, trimmed)
            } else {
                format!("{}.{}", int_part, trimmed)
            }
        }
    }

    pub fn to_f64(self) -> f64 {
        self.to_decimal_string().parse::<f64>().unwrap_or(0.0)
    }
}

pub fn div_round_half_up(num: i128, den: i128) -> i128 {
    let neg = (num < 0) ^ (den < 0);
    let n = num.unsigned_abs();
    let d = den.unsigned_abs();
    let q = n / d;
    let r = n % d;
    let rounded = if r.saturating_mul(2) >= d { q + 1 } else { q };
    if neg {
        -(rounded as i128)
    } else {
        rounded as i128
    }
}

impl Add for Fixed {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl Sub for Fixed {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl Neg for Fixed {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_decimal_string())
    }
}

impl Serialize for Fixed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0 % SCALE == 0 {
            let i = (self.0 / SCALE) as i64;
            serializer.serialize_i64(i)
        } else {
            serializer.serialize_f64(self.to_f64())
        }
    }
}

impl<'de> Deserialize<'de> for Fixed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(deserializer)?;
        match v {
            serde_json::Value::Number(n) => {
                Fixed::parse_str(&n.to_string()).map_err(serde::de::Error::custom)
            }
            serde_json::Value::String(s) => {
                Fixed::parse_str(&s).map_err(serde::de::Error::custom)
            }
            _ => Err(serde::de::Error::custom(
                "expected numeric value or decimal string",
            )),
        }
    }
}
