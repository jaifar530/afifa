// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-026: the support contact shown to visitors (floating button and the home
//! page's contact section): a WhatsApp number, a support e-mail and an on/off
//! switch, set by an admin and stored in `app_settings` (migration 040).
//! Nothing else from the settings is public.

use serde::Serialize;

pub const SUPPORT_ENABLED_KEY: &str = "support_enabled";
pub const SUPPORT_WHATSAPP_KEY: &str = "support_whatsapp";
pub const SUPPORT_EMAIL_KEY: &str = "support_email";

/// What `GET /api/support-contact` returns. Both `None` while the switch is off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublicSupportContact {
    pub whatsapp: Option<String>,
    pub email: Option<String>,
}

impl PublicSupportContact {
    pub fn from_settings(enabled: bool, whatsapp: Option<String>, email: Option<String>) -> Self {
        if !enabled {
            return Self { whatsapp: None, email: None };
        }
        Self {
            whatsapp: whatsapp.filter(|v| !v.is_empty()),
            email: email.filter(|v| !v.is_empty()),
        }
    }
}

/// A WhatsApp number in international format, as `wa.me` wants it: the country
/// code and number, digits only. Spaces, dashes, dots, brackets and one leading
/// `+` or `00` are accepted and removed. 8 to 15 digits (E.164), no leading 0.
/// Empty input means "no number" (`Ok(None)`).
pub fn normalize_whatsapp(input: &str) -> Result<Option<String>, &'static str> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let rest = trimmed.strip_prefix('+').unwrap_or(trimmed);
    let mut digits: String = String::with_capacity(rest.len());
    for c in rest.chars() {
        match c {
            '0'..='9' => digits.push(c),
            ' ' | '-' | '.' | '(' | ')' => {}
            _ => return Err("invalid_whatsapp"),
        }
    }
    if !trimmed.starts_with('+') {
        if let Some(d) = digits.strip_prefix("00") {
            digits = d.to_string();
        }
    }
    if digits.len() < 8 || digits.len() > 15 || digits.starts_with('0') {
        return Err("invalid_whatsapp");
    }
    Ok(Some(digits))
}

/// A plain e-mail address: one `@`, a local part, a domain with a dot, no
/// spaces or control characters, at most 254 characters. Stored lower-case.
/// Empty input means "no address" (`Ok(None)`).
pub fn normalize_email(input: &str) -> Result<Option<String>, &'static str> {
    let v = input.trim();
    if v.is_empty() {
        return Ok(None);
    }
    if v.len() > 254 || v.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"',;:\\()[]".contains(c)) {
        return Err("invalid_email");
    }
    let Some((local, domain)) = v.split_once('@') else { return Err("invalid_email") };
    if local.is_empty() || local.len() > 64 || domain.contains('@') {
        return Err("invalid_email");
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2
        || labels.iter().any(|l| l.is_empty() || l.starts_with('-') || l.ends_with('-'))
        || labels.last().is_none_or(|tld| tld.len() < 2)
    {
        return Err("invalid_email");
    }
    Ok(Some(v.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatsapp_accepts_international_numbers() {
        assert_eq!(normalize_whatsapp("+968 9000 0000").unwrap().as_deref(), Some("96890000000"));
        assert_eq!(normalize_whatsapp("00968-9000-0000").unwrap().as_deref(), Some("96890000000"));
        assert_eq!(normalize_whatsapp("96890000000").unwrap().as_deref(), Some("96890000000"));
        assert_eq!(normalize_whatsapp("+1 (555) 010-0000").unwrap().as_deref(), Some("15550100000"));
        assert_eq!(normalize_whatsapp("   ").unwrap(), None);
    }

    #[test]
    fn whatsapp_refuses_local_or_odd_numbers() {
        for bad in ["90000000x", "0968 9000 0000", "1234567", "1234567890123456", "+", "++96890000000", "9689000ab00", "tel:96890000000"] {
            assert_eq!(normalize_whatsapp(bad), Err("invalid_whatsapp"), "{bad}");
        }
    }

    #[test]
    fn email_accepts_plain_addresses() {
        assert_eq!(normalize_email(" Support@Example.org ").unwrap().as_deref(), Some("support@example.org"));
        assert_eq!(normalize_email("a.b+c@mail.example.co").unwrap().as_deref(), Some("a.b+c@mail.example.co"));
        assert_eq!(normalize_email("").unwrap(), None);
    }

    #[test]
    fn email_refuses_malformed_addresses() {
        for bad in ["no-at.example.org", "@example.org", "a@b", "a@b.c", "a@@b.org", "a b@c.org", "a@-b.org", "a@b..org", "<a@b.org>", "a@b.org,c@d.org"] {
            assert_eq!(normalize_email(bad), Err("invalid_email"), "{bad}");
        }
    }

    #[test]
    fn public_values_are_hidden_while_switched_off() {
        let off = PublicSupportContact::from_settings(false, Some("96890000000".into()), Some("a@b.org".into()));
        assert_eq!(off, PublicSupportContact { whatsapp: None, email: None });
        let on = PublicSupportContact::from_settings(true, Some(String::new()), Some("a@b.org".into()));
        assert_eq!(on, PublicSupportContact { whatsapp: None, email: Some("a@b.org".into()) });
    }
}
