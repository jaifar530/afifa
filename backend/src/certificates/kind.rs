// SPDX-License-Identifier: AGPL-3.0-or-later

//! Certificate kinds (AF-018 plan, section 1): a label on a template, used for filtering and
//! default wording; no logic hangs on it. The keys match the `kind` CHECK of migration 050.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Completion,
    Memorization,
    Attendance,
    Appreciation,
}

impl Kind {
    pub const ALL: [Kind; 4] = [
        Kind::Completion,
        Kind::Memorization,
        Kind::Attendance,
        Kind::Appreciation,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Completion => "completion",
            Kind::Memorization => "memorization",
            Kind::Attendance => "attendance",
            Kind::Appreciation => "appreciation",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == s)
    }

    /// The certificate's name in a sentence («شهادة إتمام»).
    pub fn label(self, locale: &str) -> &'static str {
        match (self, locale) {
            (Kind::Completion, "en") => "certificate of completion",
            (Kind::Memorization, "en") => "certificate of memorisation",
            (Kind::Attendance, "en") => "certificate of attendance",
            (Kind::Appreciation, "en") => "certificate of appreciation",
            (Kind::Completion, "fr") => "certificat d'achèvement",
            (Kind::Memorization, "fr") => "certificat de mémorisation",
            (Kind::Attendance, "fr") => "certificat d'assiduité",
            (Kind::Appreciation, "fr") => "certificat de reconnaissance",
            (Kind::Completion, _) => "شهادة إتمام",
            (Kind::Memorization, _) => "شهادة حفظ",
            (Kind::Attendance, _) => "شهادة حضور",
            (Kind::Appreciation, _) => "شهادة شكر وتقدير",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_labels_avoid_ijazah_words() {
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.key()), Some(k));
            for locale in ["ar", "en", "fr"] {
                assert!(
                    crate::certificates::doc::find_ijazah_word(k.label(locale)).is_none(),
                    "{k:?} {locale}"
                );
            }
        }
        assert_eq!(Kind::parse("ijazah"), None);
        assert_eq!(Kind::Completion.label("ar"), "شهادة إتمام");
        assert_eq!(Kind::Completion.label("xx"), "شهادة إتمام");
    }
}
