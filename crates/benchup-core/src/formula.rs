//! Unit-aware input shared by Design tools and saved component expressions.
use crate::LengthUnit;

pub const MAX_INPUT_LEN: usize = 512;
fn formula_example() -> &'static str {
    tr!("precision.enter_a_formula_such_as_60cm_89mm_or")
}

pub fn length(input: &str, unit: LengthUnit) -> Result<f64, &'static str> {
    parse_length(input, unit, None)
}

pub fn scalar(input: &str) -> Result<f64, &'static str> {
    Formula::parse(input, false, 1., None).map(|v| v.number)
}

// A stored recipe keeps millimetres as its implicit unit independently
// of the active project. W is a length, so W * W cannot be a pull length.
pub(crate) fn component_mm(input: &str, width_mm: f64) -> Result<f64, &'static str> {
    parse_length(input, LengthUnit::Millimeters, Some(width_mm / 1000.)).map(|v| v * 1000.)
}

fn parse_length(input: &str, unit: LengthUnit, width: Option<f64>) -> Result<f64, &'static str> {
    let mut value = Formula::parse(input, true, unit.factor(), width)?;
    match value.dimension {
        0 => value.number *= unit.factor(),
        1 => {}
        _ => return Err(tr!("precision.the_formula_must_produce_a_length_not_an")),
    }
    value.finite().map(|value| value.number)
}

fn unit_factor(unit: &str) -> Result<f64, &'static str> {
    Ok(match unit.to_ascii_lowercase().as_str() {
        "m" | "meter" | "meters" | "metre" | "metres" => 1.,
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => 0.001,
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => 0.01,
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => 1000.,
        "in" | "inch" | "inches" | "\"" => 0.0254,
        "ft" | "foot" | "feet" | "'" => 0.3048,
        "yd" | "yard" | "yards" => 0.9144,
        _ => return Err(tr!("precision.use_length_units_mm_cm_m_km_in")),
    })
}

#[derive(Clone, Copy)]
struct Quantity {
    number: f64,
    // Bare numbers are scalars in products and use the selected unit in sums.
    dimension: i32,
}

impl Quantity {
    fn finite(self) -> Result<Self, &'static str> {
        if self.number.is_finite() {
            Ok(self)
        } else {
            Err(tr!("precision.the_formula_must_produce_a_finite_value"))
        }
    }
}

struct Formula<'a> {
    input: &'a str,
    cursor: usize,
    depth: usize,
    width: Option<f64>,
    allow_units: bool,
    default_length_factor: f64,
}

impl<'a> Formula<'a> {
    fn parse(
        input: &'a str,
        allow_units: bool,
        default_length_factor: f64,
        width: Option<f64>,
    ) -> Result<Quantity, &'static str> {
        if input.len() > MAX_INPUT_LEN {
            return Err(tr!("precision.the_formula_is_too_long"));
        }
        let mut parser = Self {
            input,
            cursor: 0,
            width,
            depth: 0,
            allow_units,
            default_length_factor,
        };
        let value = parser.sum()?;
        if parser.peek().is_some() {
            return Err(formula_example());
        }
        value.finite()
    }

    fn peek(&mut self) -> Option<u8> {
        while self
            .input
            .as_bytes()
            .get(self.cursor)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.cursor += 1;
        }
        self.input.as_bytes().get(self.cursor).copied()
    }

    fn sum(&mut self) -> Result<Quantity, &'static str> {
        let mut value = self.product()?;
        while let Some(operator @ (b'+' | b'-')) = self.peek() {
            self.cursor += 1;
            let mut rhs = self.product()?;
            if value.dimension != rhs.dimension {
                if matches!((value.dimension, rhs.dimension), (0, 1) | (1, 0)) {
                    if value.dimension == 0 {
                        value.number *= self.default_length_factor;
                    } else {
                        rhs.number *= self.default_length_factor;
                    }
                    value.dimension = 1;
                    rhs.dimension = 1;
                } else {
                    return Err(tr!(
                        "precision.add_or_subtract_quantities_with_matching_units"
                    ));
                }
            }
            value.number = if operator == b'+' {
                value.number + rhs.number
            } else {
                value.number - rhs.number
            };
            value = value.finite()?;
        }
        Ok(value)
    }

    fn product(&mut self) -> Result<Quantity, &'static str> {
        let mut value = self.unary()?;
        while let Some(operator @ (b'*' | b'/')) = self.peek() {
            self.cursor += 1;
            let rhs = self.unary()?;
            if operator == b'*' {
                value.number *= rhs.number;
                value.dimension += rhs.dimension;
            } else {
                if rhs.number == 0. {
                    return Err(tr!("precision.cannot_divide_by_zero"));
                }
                value.number /= rhs.number;
                value.dimension -= rhs.dimension;
            }
            value = value.finite()?;
        }
        Ok(value)
    }

    fn unary(&mut self) -> Result<Quantity, &'static str> {
        let mut sign = 1.;
        while let Some(operator @ (b'+' | b'-')) = self.peek() {
            self.cursor += 1;
            if operator == b'-' {
                sign = -sign;
            }
        }
        let mut value = self.primary()?;
        value.number *= sign;
        Ok(value)
    }

    fn unit_suffix(&mut self) -> &'a str {
        self.peek();
        let start = self.cursor;
        if matches!(self.input.as_bytes().get(self.cursor), Some(b'\'' | b'"')) {
            self.cursor += 1;
        } else {
            while self
                .input
                .as_bytes()
                .get(self.cursor)
                .is_some_and(u8::is_ascii_alphabetic)
            {
                self.cursor += 1;
            }
        }
        &self.input[start..self.cursor]
    }

    fn decimal_number(&mut self) -> Result<f64, &'static str> {
        self.peek();
        let start = self.cursor;
        let bytes = self.input.as_bytes();
        while bytes.get(self.cursor).is_some_and(u8::is_ascii_digit) {
            self.cursor += 1;
        }
        if bytes.get(self.cursor) == Some(&b'.') {
            self.cursor += 1;
            while bytes.get(self.cursor).is_some_and(u8::is_ascii_digit) {
                self.cursor += 1;
            }
        }
        if matches!(bytes.get(self.cursor), Some(b'e' | b'E')) {
            self.cursor += 1;
            if matches!(bytes.get(self.cursor), Some(b'+' | b'-')) {
                self.cursor += 1;
            }
            while bytes.get(self.cursor).is_some_and(u8::is_ascii_digit) {
                self.cursor += 1;
            }
        }
        self.input[start..self.cursor]
            .parse::<f64>()
            .map_err(|_| formula_example())
    }

    /// Read a fraction as part of a literal before applying its unit suffix.
    /// Other division (units, parentheses, signed operands) stays in product().
    fn fraction(&mut self, numerator: f64) -> Result<Option<f64>, &'static str> {
        let saved = self.cursor;
        if self.peek() == Some(b'/') {
            self.cursor += 1;
            if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                let denominator = self.decimal_number()?;
                if denominator == 0. {
                    return Err(tr!("precision.cannot_divide_by_zero"));
                }
                return Ok(Some(numerator / denominator));
            }
        }
        self.cursor = saved;
        Ok(None)
    }

    fn number(&mut self) -> Result<f64, &'static str> {
        let whole = self.decimal_number()?;
        let saved = self.cursor;
        // Whitespace separates the whole and fractional parts in 5 1/2.
        if self.peek().is_some_and(|c| c.is_ascii_digit()) && self.cursor > saved {
            let numerator = self.decimal_number()?;
            if let Some(fraction) = self.fraction(numerator)? {
                return Ok(whole + fraction);
            }
        }
        self.cursor = saved;
        if let Some(fraction) = self.fraction(whole)? {
            // Bare division retains its usual left associativity in product().
            if self
                .peek()
                .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'\'' | b'"'))
            {
                return Ok(fraction);
            }
        }
        self.cursor = saved;
        Ok(whole)
    }

    fn primary(&mut self) -> Result<Quantity, &'static str> {
        if let Some(width) = self.width
            && matches!(self.peek(), Some(b'W' | b'w'))
        {
            self.cursor += 1;
            return Quantity {
                number: width,
                dimension: 1,
            }
            .finite();
        }
        let mut value = if self.peek() == Some(b'(') {
            if self.depth >= 32 {
                return Err(tr!("precision.use_fewer_nested_parentheses"));
            }
            self.depth += 1;
            self.cursor += 1;
            let value = self.sum()?;
            if self.peek() != Some(b')') {
                return Err(tr!("precision.close_each_opening_parenthesis"));
            }
            self.cursor += 1;
            self.depth -= 1;
            value
        } else {
            Quantity {
                number: self.number()?,
                dimension: 0,
            }
        };
        let suffix = self.unit_suffix();
        if !suffix.is_empty() {
            if !self.allow_units {
                return Err(tr!(
                    "precision.scale_factors_must_use_numbers_without_units"
                ));
            }
            let factor = unit_factor(suffix)?;
            value.number *= factor;
            value.dimension += 1;
            // A feet/inches pair is one signed literal: -5' 6 1/2".
            if factor == LengthUnit::Feet.factor() {
                let saved = self.cursor;
                if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    let inches = self.number()?;
                    let suffix = self.unit_suffix();
                    if !suffix.is_empty() && unit_factor(suffix)? == LengthUnit::Inches.factor() {
                        value.number += inches * LengthUnit::Inches.factor();
                    } else {
                        self.cursor = saved;
                    }
                }
            }
        }
        value.finite()
    }
}

pub fn positive_length(input: &str, unit: LengthUnit) -> Result<f64, &'static str> {
    let value = length(input, unit)?;
    if value > 1e-7 && value <= 1e7 {
        Ok(value)
    } else {
        Err(tr!("precision.enter_a_positive_length_between_0_0000001_m"))
    }
}
