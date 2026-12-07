use crate::{FraMathError, Result};

fn full_mul(
    a: u128,
    b: u128,
) -> (u128, u128) {
    const LOW_MASK: u128 = u64::MAX as u128;
    let (a_high, a_low) = (a >> 64, a & LOW_MASK);
    let (b_high, b_low) = (b >> 64, b & LOW_MASK);

    let low_low = a_low * b_low;
    let low_high = a_low * b_high;
    let high_low = a_high * b_low;
    let high_high = a_high * b_high;

    let middle = (low_low >> 64) + (low_high & LOW_MASK) + (high_low & LOW_MASK);
    let low = (middle << 64) | (low_low & LOW_MASK);
    let high = high_high + (low_high >> 64) + (high_low >> 64) + (middle >> 64);
    (high, low)
}

pub(crate) fn mul_div_floor(
    a: u128,
    b: u128,
    divisor: u128,
) -> Result<u128> {
    if divisor == 0 {
        return Err(FraMathError::Overflow);
    }
    let (high, low) = full_mul(a, b);
    if high == 0 {
        return Ok(low / divisor);
    }
    if high >= divisor {
        return Err(FraMathError::Overflow);
    }

    let mut remainder = high;
    let mut quotient = 0u128;
    for bit in (0..128).rev() {
        let carry = remainder >> 127;
        remainder = (remainder << 1) | ((low >> bit) & 1);
        if carry == 1 || remainder >= divisor {
            remainder = remainder.wrapping_sub(divisor);
            quotient |= 1 << bit;
        }
    }
    Ok(quotient)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_native_when_product_fits() {
        let cases = [
            (0, 5, 3),
            (7, 9, 2),
            (u64::MAX as u128, u64::MAX as u128, 7),
            (1 << 100, 3, 5),
        ];
        for (a, b, divisor) in cases {
            assert_eq!(mul_div_floor(a, b, divisor), Ok(a * b / divisor));
        }
    }

    #[test]
    fn handles_products_above_u128() {
        assert_eq!(mul_div_floor(1 << 127, 6, 4), Ok(3 << 126));
        assert_eq!(
            mul_div_floor(u128::MAX, u128::MAX, u128::MAX),
            Ok(u128::MAX)
        );
        assert_eq!(mul_div_floor(u128::MAX, 3, 4), Ok(u128::MAX / 4 * 3 + 2));
    }

    #[test]
    fn rejects_quotients_above_u128_and_zero_divisor() {
        assert_eq!(mul_div_floor(u128::MAX, 2, 1), Err(FraMathError::Overflow));
        assert_eq!(mul_div_floor(1, 1, 0), Err(FraMathError::Overflow));
    }
}
