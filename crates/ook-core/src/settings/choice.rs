//! A setting picked from a short list (Theme, Font): ook-reader's `Choice`, which the settings
//! table stores by slug and the pickers label.

/// One of a setting's options: its slug (what the `settings` table stores) and its label (what
/// the reader reads).
pub trait Choice: Copy + PartialEq + Default + 'static {
    /// Every option, in the order a picker lists them.
    fn all() -> &'static [Self];
    fn slug(self) -> &'static str;
    fn label(self) -> &'static str;

    /// The option stored as `slug`, or the default for a slug this build doesn't know (a newer
    /// Ook's, or a damaged row): a stored setting never fails to read.
    fn from_slug(slug: &str) -> Self {
        Self::all()
            .iter()
            .copied()
            .find(|choice| choice.slug() == slug)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fmt::Debug;

    use super::*;
    use crate::settings::{FontFamily, Theme};

    fn assert_slugs_round_trip<T: Choice + Debug>() {
        for &choice in T::all() {
            assert_eq!(T::from_slug(choice.slug()), choice);
        }

        assert_eq!(T::from_slug("no-such-slug"), T::default());

        let slugs: HashSet<&str> = T::all().iter().map(|choice| choice.slug()).collect();
        assert_eq!(
            slugs.len(),
            T::all().len(),
            "the picker marks the selected option by slug, so a shared slug would tick the wrong row",
        );
    }

    #[test]
    fn every_choice_survives_a_slug_round_trip_and_the_slugs_are_distinct() {
        assert_slugs_round_trip::<Theme>();
        assert_slugs_round_trip::<FontFamily>();
    }
}
