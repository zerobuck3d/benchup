//! Typed dimensions are converted to meters before reaching geometry operations.
use super::*;
use benchup_core::{LengthUnit, UnitSettings};
use benchup_core::tr;

use benchup_core::formula::scalar;
pub(super) use benchup_core::formula::{MAX_INPUT_LEN, length, positive_length};

/// Keep drag speed and limits in the stored units. Only the text uses the
/// project units. egui also parses unchanged text on blur, so never write
/// a rounded display value back over a more precise measurement.
fn measurement_drag(
    value: &mut f64,
    format: impl Fn(f64) -> String + Copy + 'static,
    parse: impl Fn(&str) -> Option<f64> + 'static,
) -> egui::DragValue<'_> {
    let original = *value;
    egui::DragValue::new(value)
        .clamp_existing_to_range(false)
        .update_while_editing(false)
        .custom_formatter(move |v, _| format(v))
        .custom_parser(move |text| {
            if text == format(original) { None } else { parse(text) }
        })
}

pub(super) fn length_drag(value: &mut f64, units: UnitSettings) -> egui::DragValue<'_> {
    length_drag_scaled(value, units, 1.)
}

pub(super) fn mm_drag(value: &mut f64, units: UnitSettings) -> egui::DragValue<'_> {
    length_drag_scaled(value, units, 1000.)
}

fn length_drag_scaled(value: &mut f64, units: UnitSettings, scale: f64) -> egui::DragValue<'_> {
    let format = move |v| units.format_workshop_length(v / scale);
    measurement_drag(value, format, move |text| {
        length(text, units.length).ok().map(|meters| meters * scale)
    })
    .speed(0.0001 * scale)
}

pub(super) fn angle_drag(value: &mut f64, units: UnitSettings) -> egui::DragValue<'_> {
    let format = move |v| units.format_angle(v);
    measurement_drag(value, format, move |text| angle(text, units.angle).ok())
}

/// Bare angles use the display unit; a suffix can override it for the whole formula.
pub(super) fn angle(input: &str, unit: benchup_core::AngleUnit) -> Result<f64, &'static str> {
    let input = input.trim();
    let lower = input.to_ascii_lowercase();
    let (formula, factor) = [
        ("degrees", 1.),
        ("degree", 1.),
        ("deg", 1.),
        ("°", 1.),
        ("radians", 180. / std::f64::consts::PI),
        ("radian", 180. / std::f64::consts::PI),
        ("grad", 0.9),
        ("gon", 0.9),
        ("rad", 180. / std::f64::consts::PI),
    ]
    .into_iter()
    .find_map(|(suffix, factor)| {
        lower
            .ends_with(suffix)
            .then(|| (&input[..input.len() - suffix.len()], factor))
    })
    .unwrap_or((input, unit.factor()));
    scalar(formula)
        .map(|value| value * factor)
        .and_then(|degrees| {
            if degrees.is_finite() {
                Ok(degrees)
            } else {
                Err(tr!("precision.enter_a_finite_angle"))
            }
        })
}

pub(super) fn modeling_value_with_units(
    tool: Tool,
    input: &str,
    units: benchup_core::UnitSettings,
) -> Result<f64, &'static str> {
    if tool == Tool::Rotate {
        angle(input, units.angle)
    } else {
        modeling_value(tool, input, units.length)
    }
}

pub(super) fn modeling_value(
    tool: Tool,
    input: &str,
    unit: LengthUnit,
) -> Result<f64, &'static str> {
    if tool == Tool::Rotate {
        return angle(input, benchup_core::AngleUnit::Degrees);
    }
    if tool != Tool::Scale {
        return length(input, unit);
    }
    scalar(input).map(f64::abs)
}

impl BenchUpApp {
    pub(super) fn line_preview_snap(&self) -> Option<Snap> {
        let mut snap = self.snap?;
        if self.tool == Tool::Line
            && let Some(start) = self.line_start
            && let Ok(length) = positive_length(&self.length_input, self.doc.display.units.length)
            && let Some(direction) = (snap.point - start).try_normalize()
        {
            snap.point = start + direction * length;
            if self
                .drawing_axis_guides
                .iter()
                .chain(self.drawing_guide.iter())
                .any(|g| (snap.point - g.origin).cross(g.axis.vector()).length() > 1e-6)
            {
                snap.kind = self
                    .preview_alignment()
                    .map(Inference::Axis)
                    .unwrap_or(Inference::Plane);
            } else if !matches!(snap.kind, Inference::Axis(_) | Inference::OnAxis(_)) {
                snap.kind = Inference::Plane;
            }
        }
        Some(snap)
    }

    pub(super) fn precision_available(&self) -> bool {
        self.measurement_precision_available()
            || (self.tool == Tool::Line && self.line_start.is_some())
            || (self.drawing.is_some() && self.sketch_thickness().is_none())
            || self.sketch_thickness_input_available()
            || self.modeling.as_ref().is_some_and(|edit| {
                self.tool != Tool::Rotate
                    || edit
                        .rotation
                        .as_ref()
                        .is_some_and(|rotation| rotation.reference.is_some())
            })
            || self.last_move_copy.is_some()
    }

    pub(super) fn dimension_has_typed_value(&self) -> bool {
        // Tab can insert the rectangle separator before either side is typed.
        self.length_input
            .chars()
            .any(|c| !c.is_whitespace() && !(self.rect_fields_active() && c == ','))
    }

    pub(super) fn precise_drawing_points(&self) -> Result<Vec<DVec3>, &'static str> {
        if self.tool == Tool::Arc {
            return self.arc_points(true);
        }
        let points = self.raw_drawing_points();
        let Some(drawing) = &self.drawing else {
            return Ok(points);
        };
        if self.length_input.trim().is_empty() {
            return Ok(points);
        }
        let origin = drawing.origin;
        let delta = self.snap.map_or(DVec3::ZERO, |snap| snap.point - origin);
        match self.tool {
            tool if tool.is_rectangle() => {
                // Either side may be left empty (Tab-separated floating inputs)
                // to keep the size under the cursor.
                let (width, height) = self
                    .length_input
                    .split_once(',')
                    .unwrap_or((self.length_input.as_str(), ""));
                let side = |typed: &str, live: f64| {
                    if typed.trim().is_empty() {
                        (live > 1e-7 || self.tool == Tool::Sketch)
                            .then_some(live)
                            .ok_or(tr!("precision.enter_width_height_such_as_5m_50mm"))
                    } else {
                        positive_length(typed, self.doc.display.units.length)
                    }
                };
                let direction = |value: f64| if value < 0. { -1. } else { 1. };
                let [u, v] = [delta.dot(drawing.u), delta.dot(drawing.v)];
                let rectangle = |width, height| {
                    let a = drawing.u * width * direction(u);
                    let b = drawing.v * height * direction(v);
                    vec![origin, origin + a, origin + a + b, origin + b, origin]
                };
                let width = side(width, u.abs());
                let height = side(height, v.abs());
                if self.tool == Tool::Sketch && (width.is_err() || height.is_err()) {
                    let candidate = rectangle(width.unwrap_or(u.abs()), height.unwrap_or(v.abs()));
                    if let Some(fit) = self.sketch_rectangle(&candidate)
                        && (width.is_ok() || fit.edge_locks[0])
                        && (height.is_ok() || fit.edge_locks[1])
                    {
                        return Ok(candidate);
                    }
                }
                Ok(rectangle(width?, height?))
            }
            Tool::Circle | Tool::Polygon => {
                let radius = positive_length(&self.length_input, self.doc.display.units.length)?;
                let delta = delta.try_normalize().unwrap_or(drawing.u) * radius;
                let tangent = drawing.normal.cross(delta);
                let sides = if self.tool == Tool::Circle {
                    48
                } else {
                    self.polygon_sides
                };
                Ok((0..=sides)
                    .map(|i| {
                        let angle = (i % sides) as f64 * std::f64::consts::TAU / sides as f64;
                        origin + delta * angle.cos() + tangent * angle.sin()
                    })
                    .collect())
            }
            Tool::Freehand => {
                let target = positive_length(&self.length_input, self.doc.display.units.length)?;
                let current: f64 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
                if current <= 1e-7 {
                    return Err(tr!(
                        "precision.draw_a_stroke_before_setting_its_total_length"
                    ));
                }
                Ok(points
                    .into_iter()
                    .map(|p| origin + (p - origin) * (target / current))
                    .collect())
            }
            _ => Ok(points),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn length(input: &str) -> Result<f64, &'static str> {
        super::length(input, LengthUnit::Meters)
    }

    fn positive_length(input: &str) -> Result<f64, &'static str> {
        super::positive_length(input, LengthUnit::Meters)
    }

    fn modeling_value(tool: Tool, input: &str) -> Result<f64, &'static str> {
        super::modeling_value(tool, input, LengthUnit::Meters)
    }

    #[test]
    fn workshop_edits_parse_project_units_without_rounding_on_focus_loss() {
        use crate::test_ui::ContextExt as _;
        let units = UnitSettings {
            length: LengthUnit::Inches,
            length_format: benchup_core::LengthFormat::Fractional,
            ..Default::default()
        };
        for in_mm in [false, true] {
            let scale = if in_mm { 1000. } else { 1. };
            let ctx = egui::Context::default();
            let frame = |value: &mut f64, events| {
                let mut rect = Rect::NOTHING;
                let _ = ctx.run_test_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                    let field = if in_mm { mm_drag(value, units) } else { length_drag(value, units) };
                    rect = ui.add(field.range(0. ..=0.1 * scale)).rect;
                });
                rect.center()
            };
            let mut value = 0.003 * scale;
            for (text, expected) in [
                (None, 0.003), // 1/8 in is only the rounded display value.
                (Some("1 1/2"), 0.0381),
                (Some("5mm"), 0.005),
                (Some("1/4 in"), 0.00635),
                (Some("10"), 0.1),
            ] {
                let pos = frame(&mut value, vec![]);
                for pressed in [true, false] {
                    frame(&mut value, vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos, pressed, button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]);
                }
                frame(&mut value, vec![]);
                if let Some(text) = text {
                    frame(&mut value, vec![egui::Event::Text(text.into())]);
                }
                frame(&mut value, vec![egui::Event::Key {
                    key: Key::Enter, physical_key: None, pressed: true, repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
                frame(&mut value, vec![]);
                assert!((value - expected * scale).abs() < 1e-10, "{text:?}: {value}");
            }
        }
    }

    #[test]
    fn rotation_angles_support_display_units_suffixes_and_signed_formulas() {
        use benchup_core::AngleUnit;
        for (input, unit, expected) in [
            ("(45 + 45) / 2", AngleUnit::Degrees, 45.),
            ("-90°", AngleUnit::Radians, -90.),
            ("100gon", AngleUnit::Degrees, 90.),
            ("(1 + 1) rad", AngleUnit::Gradians, 2_f64.to_degrees()),
            ("1", AngleUnit::Radians, 1_f64.to_degrees()),
            ("100", AngleUnit::Gradians, 90.),
        ] {
            assert!((angle(input, unit).unwrap() - expected).abs() < 1e-9);
        }
        for invalid in ["NaN", "inf", "1e999", "45m", "1 / 0", ""] {
            assert!(angle(invalid, AngleUnit::Degrees).is_err());
        }
    }

    #[test]
    fn fractional_inches_and_feet_work_in_signed_lengths_and_formulas() {
        for (input, inches) in [
            ("5 1/2 in", 5.5),
            ("1/2in", 0.5),
            ("-5 1/2 inches", -5.5),
            ("2 ft 3 1/4 in", 27.25),
            ("2'3 1/4\"", 27.25),
            ("-2' 3 1/4\"", -27.25),
            ("0 ft 1/2 in", 0.5),
            ("5 1/2 in + 1/4 in", 5.75),
            ("(5 1/2 in - 1/2 in) / 2", 2.5),
            ("2 * 5 1/2 in", 11.),
            ("2ft - 3 1/4in", 20.75),
        ] {
            assert!(
                (length(input).unwrap() - inches * 0.0254).abs() < 1e-10,
                "{input}"
            );
        }
        for (input, inches) in [("5 1/2", 5.5), ("1/2", 0.5), ("-5 1/2", -5.5)] {
            assert!(
                (super::length(input, LengthUnit::Inches).unwrap() - inches * 0.0254).abs() < 1e-10
            );
        }
        // Displayed fractions can be pasted back regardless of the current unit.
        for unit in [LengthUnit::Inches, LengthUnit::Feet] {
            let units = benchup_core::UnitSettings {
                length: unit,
                length_format: benchup_core::LengthFormat::Fractional,
                ..Default::default()
            };
            for inches in [-65.5, -0.5, 0., 0.125, 65.5] {
                let text = units.format_length(inches * 0.0254);
                assert!(
                    (length(&text).unwrap() - inches * 0.0254).abs() < 1e-10,
                    "{text}"
                );
            }
        }
        for invalid in ["5 1/0 in", "1/0in", "5 1/ in", "5 1/2/ in", "2ft 3cm"] {
            assert!(length(invalid).is_err(), "{invalid}");
        }
        assert!((length("12m / 3 / 2").unwrap() - 2.).abs() < 1e-10);
        assert!((length("12 / 3 / 2").unwrap() - 2.).abs() < 1e-10);
    }

    #[test]
    fn selected_length_units_apply_to_bare_values_but_not_multipliers_or_explicit_units() {
        for (input, expected) in [
            ("60", 0.6),
            ("60 - 8.9", 0.511),
            ("60 - 89mm", 0.511),
            ("89mm + 60", 0.689),
            ("2 * 60", 1.2),
            ("2 * 60cm", 1.2),
            ("(60 - 8.9)mm", 0.0511),
            ("(60 - 89mm) / 2", 0.2555),
            ("1m", 1.),
        ] {
            assert!(
                (super::length(input, LengthUnit::Centimeters).unwrap() - expected).abs() < 1e-10,
                "{input}"
            );
        }
        assert_eq!(super::length("2", LengthUnit::Feet), Ok(0.6096));
        assert_eq!(
            super::modeling_value(Tool::Scale, "2", LengthUnit::Feet),
            Ok(2.)
        );
        assert!(super::length("1e308", LengthUnit::Kilometers).is_err());
    }

    #[test]
    fn lengths_convert_explicit_units_and_default_to_meters() {
        for (input, expected) in [
            ("5", 5.),
            ("5m", 5.),
            ("50mm", 0.05),
            ("5cm", 0.05),
            (" 5 CM ", 0.05),
            ("-50 mm", -0.05),
            ("1e2cm", 1.),
            ("2km", 2000.),
            ("2in", 0.0508),
            ("2\"", 0.0508),
            ("3ft", 0.9144),
            ("3'", 0.9144),
            ("1yd", 0.9144),
        ] {
            assert!((length(input).unwrap() - expected).abs() < 1e-10, "{input}");
        }
    }

    #[test]
    fn invalid_units_and_nonfinite_dimensions_are_rejected() {
        for input in ["", "m", "5kg", "5m,50mm", "1.2.3cm", "NaN", "inf", "1e999m"] {
            assert!(length(input).is_err(), "{input}");
        }
        for input in ["0cm", "-5cm", "1e-12mm", "1e9km"] {
            assert!(positive_length(input).is_err(), "{input}");
        }
        assert_eq!(modeling_value(Tool::Scale, "0.5"), Ok(0.5));
        assert_eq!(modeling_value(Tool::Scale, "-0.5"), Ok(0.5));
        assert_eq!(modeling_value(Tool::Scale, "-(1 + 1) / 4"), Ok(0.5));
        assert_eq!(modeling_value(Tool::Move, "-0.5"), Ok(-0.5));
        assert!(modeling_value(Tool::Scale, "5cm").is_err());
    }

    #[test]
    fn formulas_respect_units_precedence_parentheses_and_signs() {
        for (input, expected) in [
            ("60cm - 89mm", 0.511),
            ("60cm-89mm", 0.511),
            ("(60cm - 89mm) / 2", 0.2555),
            ("(60 - 8.9)cm", 0.511),
            ("5cm * 2", 0.1),
            ("2 * 5cm", 0.1),
            ("1m + 2 * 5cm", 1.1),
            ("1 + 2 * 3", 7.),
            ("1m + 2", 3.),
            ("-(60cm - 89mm)", -0.511),
            ("60cm - -89mm", 0.689),
            ("1e-2m + 5mm", 0.015),
            ("1m / (2m / 3m)", 1.5),
            ("(2m * 3m) / 1m", 6.),
            ("2ft - 6in", 0.4572),
        ] {
            assert!((length(input).unwrap() - expected).abs() < 1e-10, "{input}");
        }
        assert_eq!(modeling_value(Tool::Scale, "(1 + 2) / 6"), Ok(0.5));
    }

    #[test]
    fn invalid_formulas_do_not_produce_a_length() {
        for input in [
            "60cm -",
            "1m / 0",
            "1m / (1 - 1)",
            "(1m + 5cm",
            "1m + 5cm)",
            "1m * 2m",
            "(2m)cm",
            "1m + 2m * 3m",
            "1m + 5kg",
            "2(5cm)",
            "1e-",
            "1e308 * 1e308",
            "sqrt(2m)",
            "()",
            "1m / / 2",
            "1m;2m",
        ] {
            assert!(length(input).is_err(), "{input}");
        }
        assert!(positive_length("89mm - 60cm").is_err());
        assert!(length(&"1".repeat(MAX_INPUT_LEN + 1)).is_err());
        assert!(length(&format!("{}1m{}", "(".repeat(33), ")".repeat(33))).is_err());
        assert!(modeling_value(Tool::Scale, "1m / 2m").is_err());
    }
}
