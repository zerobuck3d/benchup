//! Turning an estimate into a price: labour at an hourly rate, a markup on cost, an
//! optional tax and a rounding rule for the total. Rates and prices are entered
//! without tax, in the currency chosen in Settings.
use benchup_core::tr;

/// A tax added to the price. The name is the user's own text, such as "VAT", "GST"
/// or "Sales tax", and is never translated.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Tax {
    pub name: String,
    pub rate_percent: f64,
}

impl Tax {
    /// The name shown in totals: the user's name, or a generic "Tax".
    pub(crate) fn label(&self) -> &str {
        match self.name.trim() {
            "" => tr!("estimate_pricing.tax"),
            name => name,
        }
    }

    fn active(&self) -> bool {
        self.rate_percent > 0.
    }
}

/// How the total is rounded once tax is added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Rounding {
    #[default]
    None,
    /// To the nearest multiple of this many units of the currency.
    To(u32),
}

impl Rounding {
    pub(crate) const STEPS: [u32; 5] = [1, 5, 10, 50, 100];

    pub(crate) fn label(self) -> String {
        match self {
            Self::None => tr!("estimate_pricing.no_rounding").to_owned(),
            Self::To(step) => tr!("estimate_pricing.round_to", step = step),
        }
    }

    fn apply(self, total: f64) -> f64 {
        match self {
            Self::To(step) if step > 0 => (total / f64::from(step)).round() * f64::from(step),
            _ => total,
        }
    }
}

/// The pricing preferences. They apply to every project, like the catalog prices.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Pricing {
    /// Labour per hour of hands-on work, without tax.
    pub hourly_rate: f64,
    /// Added on top of the cost: price = cost × (1 + markup / 100).
    pub markup_percent: f64,
    /// Taxes on the price. The app edits one, kept in a list so that more can be
    /// added later without changing the saved format. An empty list or a zero rate
    /// means no tax.
    pub taxes: Vec<Tax>,
    pub rounding: Rounding,
}

impl Pricing {
    pub(crate) fn sanitize(&mut self) {
        let valid = |value: f64| if value.is_finite() && value >= 0. { value } else { 0. };
        self.hourly_rate = valid(self.hourly_rate);
        self.markup_percent = valid(self.markup_percent);
        for tax in &mut self.taxes {
            tax.rate_percent = valid(tax.rate_percent);
        }
        if self.rounding == Rounding::To(0) {
            self.rounding = Rounding::None;
        }
    }

    /// The tax the app edits, added when it is first changed.
    pub(crate) fn tax_mut(&mut self) -> &mut Tax {
        if self.taxes.is_empty() {
            self.taxes.push(Tax::default());
        }
        &mut self.taxes[0]
    }

    /// The price of `minutes` of hands-on work and `materials` bought, step by step.
    pub(crate) fn quote(&self, minutes: f64, materials: f64) -> Quote {
        let labour = minutes.max(0.) / 60. * self.hourly_rate;
        let cost = materials + labour;
        let markup = cost * self.markup_percent / 100.;
        let price = cost + markup;
        let taxes: Vec<TaxLine> = self
            .taxes
            .iter()
            .filter(|tax| tax.active())
            .map(|tax| TaxLine {
                label: tax.label().to_owned(),
                rate_percent: tax.rate_percent,
                amount: price * tax.rate_percent / 100.,
            })
            .collect();
        let before_rounding = price + taxes.iter().map(|tax| tax.amount).sum::<f64>();
        let total = self.rounding.apply(before_rounding);
        Quote {
            labour,
            materials,
            cost,
            markup,
            price,
            taxes,
            rounding: total - before_rounding,
            total,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TaxLine {
    pub label: String,
    pub rate_percent: f64,
    pub amount: f64,
}

/// Each step from cost to total. Materials + labour = cost; cost + markup = price
/// before tax; price + taxes, then rounded, = total.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quote {
    pub labour: f64,
    pub materials: f64,
    pub cost: f64,
    pub markup: f64,
    /// The price before tax.
    pub price: f64,
    pub taxes: Vec<TaxLine>,
    /// What rounding added to (or took from) the total.
    pub rounding: f64,
    pub total: f64,
}

/// A percentage without needless decimals, such as "21" or "7.5".
pub(crate) fn percent(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_applies_to_the_cost_and_tax_to_the_price_before_rounding() {
        let pricing = Pricing {
            hourly_rate: 40.,
            markup_percent: 25.,
            taxes: vec![Tax { name: "GST".into(), rate_percent: 10. }],
            rounding: Rounding::To(10),
        };
        // 90 minutes of work and 40 of materials.
        let quote = pricing.quote(90., 40.);
        assert_eq!(quote.labour, 60.);
        assert_eq!(quote.cost, 100.);
        assert_eq!(quote.markup, 25.);
        assert_eq!(quote.price, 125.);
        assert_eq!(quote.taxes, vec![TaxLine { label: "GST".into(), rate_percent: 10., amount: 12.5 }]);
        // 137.50 rounds to the nearest 10 after tax.
        assert_eq!(quote.total, 140.);
        assert_eq!(quote.rounding, 2.5);
        let down = Pricing { rounding: Rounding::To(50), ..pricing }.quote(90., 40.);
        assert_eq!(down.total, 150.);
        assert_eq!(down.rounding, 12.5);
    }

    #[test]
    fn tax_is_off_by_default_and_older_preferences_load_without_it() {
        let old: Pricing = serde_json::from_str("{}").unwrap();
        assert_eq!(old, Pricing::default());
        let quote = old.quote(120., 30.);
        assert!(quote.taxes.is_empty());
        assert_eq!(quote.labour, 0.);
        assert_eq!(quote.total, 30.);
        assert_eq!(quote.rounding, 0.);
        // A named tax with a zero rate adds no line.
        let named = Pricing { taxes: vec![Tax { name: "IVA".into(), rate_percent: 0. }], ..old };
        assert!(named.quote(120., 30.).taxes.is_empty());
    }

    #[test]
    fn the_tax_name_is_user_text_with_a_translated_default() {
        let mut tax = Tax { name: "  ".into(), rate_percent: 8. };
        assert_eq!(tax.label(), tr!("estimate_pricing.tax"));
        tax.name = "Sales tax".into();
        assert_eq!(tax.label(), "Sales tax");
        let json = serde_json::to_string(&Pricing { taxes: vec![tax.clone()], ..Default::default() }).unwrap();
        let restored: Pricing = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.taxes, vec![tax]);
    }

    #[test]
    fn invalid_values_are_cleared() {
        let mut pricing = Pricing {
            hourly_rate: f64::NAN,
            markup_percent: -5.,
            taxes: vec![Tax { name: String::new(), rate_percent: f64::INFINITY }],
            rounding: Rounding::To(0),
        };
        pricing.sanitize();
        assert_eq!(pricing.hourly_rate, 0.);
        assert_eq!(pricing.markup_percent, 0.);
        assert_eq!(pricing.taxes[0].rate_percent, 0.);
        assert_eq!(pricing.rounding, Rounding::None);
        assert_eq!(percent(21.), "21");
        assert_eq!(percent(7.5), "7.5");
    }
}
