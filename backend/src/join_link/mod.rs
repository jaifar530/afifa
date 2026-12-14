// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-030: one Afifa join link per series (`plans/AF-030-join-link.md`).
//!
//! - The code of a series (`rooms.join_code`, migration 090): 8 characters of
//!   [`ALPHABET`], shown and linked as `xxxx-xxxx` ([`display`], [`url`]),
//!   read case-insensitively without its dash ([`normalize_code`]).
//! - [`meet_link`]: the strict validator and normaliser of a pasted Google
//!   Meet link (plan 5.3).
//! - "Meet in effect" ([`meet_in_effect`], [`mode_in_effect`]): the one rule
//!   every place uses (plan 5.3): the حلقة's mode is Meet, a pasted link
//!   exists, and the admin switch [`MEET_DELIVERY_KEY`] is on.
//! - [`resolver`]: which حلقة the link means at a given instant (plan 3.2, D4,
//!   D7), as a pure function.

pub mod meet_link;
pub mod resolver;
pub mod switch;

use uuid::Uuid;

/// The characters of a join code (no `i l o 0 1`).
pub const ALPHABET: &str = "abcdefghjkmnpqrstuvwxyz23456789";
/// Characters in a stored code.
pub const CODE_LEN: usize = 8;

/// `app_settings` key of the admin switch «السماح بعقد الحلقات على Google
/// Meet». Off: every حلقة behaves as the Afifa room.
pub const MEET_DELIVERY_KEY: &str = "meet_delivery_enabled";
/// The switch is on until the admin turns it off.
pub const MEET_DELIVERY_DEFAULT: bool = true;

/// Venue values (`rooms.venue`, `sessions.venue`).
pub const VENUE_LIVEKIT: &str = "livekit";
pub const VENUE_MEET: &str = "google_meet";

/// The stored form of a code typed or linked by someone: lower case, dashes
/// and spaces ignored. `None` unless it is exactly [`CODE_LEN`] characters of
/// [`ALPHABET`] (so nothing else ever reaches the database).
pub fn normalize_code(raw: &str) -> Option<String> {
    if raw.len() > 64 {
        return None;
    }
    let code: String = raw
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (code.chars().count() == CODE_LEN && code.chars().all(|c| ALPHABET.contains(c))).then_some(code)
}

/// `k7m2p9xd` → `k7m2-p9xd`. A value that is not a stored code is returned
/// as it is.
pub fn display(code: &str) -> String {
    if code.len() == CODE_LEN && code.is_ascii() {
        format!("{}-{}", &code[..4], &code[4..])
    } else {
        code.to_string()
    }
}

/// The link of a series: `{public_base_url}/j/xxxx-xxxx`.
pub fn url(public_base_url: &str, code: &str) -> String {
    format!(
        "{}/j/{}",
        public_base_url.trim_end_matches('/'),
        display(code)
    )
}

/// How a حلقة is held at this moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The Afifa room (LiveKit).
    Livekit,
    /// Google Meet, through the pasted link.
    GoogleMeet,
    /// حضوري (AF-024): no room, no Meet.
    InPerson,
}

impl Mode {
    /// The API value (`mode` of the join answer, `join_link_hits.mode`).
    pub fn key(self) -> &'static str {
        match self {
            Mode::Livekit => VENUE_LIVEKIT,
            Mode::GoogleMeet => VENUE_MEET,
            Mode::InPerson => crate::courses::DELIVERY_IN_PERSON,
        }
    }
}

/// A pasted link is present (not blank).
pub fn has_link(link: Option<&str>) -> bool {
    link.is_some_and(|l| !l.trim().is_empty())
}

/// Plan 5.3: "Meet is in effect" for an online حلقة whose mode (its own,
/// else the series') is `venue`: the mode is Meet, a pasted link exists
/// (the حلقة's or the series'), and the admin switch is on. Anything else is
/// the Afifa room (mode Meet without a link behaves as the Afifa room).
pub fn meet_in_effect(venue: Option<&str>, has_meet_link: bool, delivery_enabled: bool) -> bool {
    venue == Some(VENUE_MEET) && has_meet_link && delivery_enabled
}

/// The mode in effect of a حلقة: حضوري for a حضوري series, else
/// [`meet_in_effect`] decides between Meet and the Afifa room.
pub fn mode_in_effect(
    delivery_mode: Option<&str>,
    venue: Option<&str>,
    has_meet_link: bool,
    delivery_enabled: bool,
) -> Mode {
    if delivery_mode == Some(crate::courses::DELIVERY_IN_PERSON) {
        Mode::InPerson
    } else if meet_in_effect(venue, has_meet_link, delivery_enabled) {
        Mode::GoogleMeet
    } else {
        Mode::Livekit
    }
}

/// SQL (on `sessions s` joined to `rooms r`): the حلقة or its series has a
/// pasted Meet link.
pub const HAS_MEET_LINK_SQL: &str =
    "(COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), '')) IS NOT NULL)";

/// SQL (on `sessions s` joined to `rooms r`): the Meet link in force for the
/// حلقة (its own, else the series').
pub const MEET_LINK_SQL: &str =
    "COALESCE(NULLIF(btrim(s.meet_link), ''), NULLIF(btrim(r.meet_link), ''))";

/// AF-030 (plan 7): what the e-mails of a series need: its join link and
/// whether it is حضوري (then its messages carry the place, not the sentence).
#[derive(Clone, Debug)]
pub struct MailLink {
    pub url: String,
    pub in_person: bool,
}

impl MailLink {
    /// The template variables `join_url` and `delivery`.
    pub fn add_to(&self, vars: crate::notifications::TemplateVars) -> crate::notifications::TemplateVars {
        vars.with("join_url", self.url.clone()).with(
            "delivery",
            if self.in_person {
                crate::courses::DELIVERY_IN_PERSON
            } else {
                "online"
            },
        )
    }
}

/// [`MailLink`] of a series (links on `public_base_url`, as
/// `GET /api/rooms/{id}/join-link`), or `None` when it does not exist.
pub async fn mail_link<'e, E>(db: E, public_base_url: &str, room_id: Uuid) -> Result<Option<MailLink>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let row: Option<(String, String)> = sqlx::query_as("SELECT join_code, delivery_mode FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(db)
        .await?;
    Ok(row.map(|(code, delivery)| MailLink {
        url: url(public_base_url, &code),
        in_person: delivery == crate::courses::DELIVERY_IN_PERSON,
    }))
}

/// The admin switch [`MEET_DELIVERY_KEY`] (default on).
pub async fn meet_delivery_enabled<'e, E>(db: E) -> Result<bool, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    crate::app_settings::get_bool(db, MEET_DELIVERY_KEY, MEET_DELIVERY_DEFAULT).await
}

/// [`meet_delivery_enabled`] for the answers that only show a mode: a
/// database error reads as the default.
pub async fn meet_delivery_enabled_or_default(db: &sqlx::PgPool) -> bool {
    meet_delivery_enabled(db)
        .await
        .unwrap_or(MEET_DELIVERY_DEFAULT)
}

/// The mode in effect of one حلقة now ([`mode_in_effect`] with its own
/// override and link, else the series'), or `None` when it does not exist.
/// For the gates of phase B2 (WebSocket join, LiveKit token).
pub async fn session_mode(
    db: &sqlx::PgPool,
    session_id: Uuid,
) -> Result<Option<Mode>, sqlx::Error> {
    let row: Option<(String, String, bool)> = sqlx::query_as(&format!(
        "SELECT r.delivery_mode, COALESCE(s.venue, r.venue), {HAS_MEET_LINK_SQL} \
         FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE s.id = $1"
    ))
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    let Some((delivery_mode, venue, has_link)) = row else {
        return Ok(None);
    };
    let enabled = meet_delivery_enabled(db).await?;
    Ok(Some(mode_in_effect(
        Some(delivery_mode.as_str()),
        Some(venue.as_str()),
        has_link,
        enabled,
    )))
}

/// The join codes (display form) of `room_ids` that the actor may see: the
/// halaqat in her room scope ([`crate::authz::push_room_scope`]: the admin
/// every one, a teacher her own, a supervisor her own and her teachers', a
/// student those where her seat is approved). Contract 2.2.
pub async fn visible_codes(
    db: &sqlx::PgPool,
    actor: crate::authz::Actor,
    room_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, String>, sqlx::Error> {
    if room_ids.is_empty() {
        return Ok(Default::default());
    }
    let mut qb = sqlx::QueryBuilder::new("SELECT r.id, r.join_code FROM rooms r WHERE r.id = ANY(");
    qb.push_bind(room_ids.to_vec());
    qb.push(")");
    crate::authz::push_room_scope(&mut qb, actor, "r");
    let rows: Vec<(Uuid, String)> = qb.build_query_as().fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .map(|(id, code)| (id, display(&code)))
        .collect())
}

/// Fills `join_code` on session answers (contract 2.2.1), for the actor.
pub async fn fill_session_codes(
    db: &sqlx::PgPool,
    actor: crate::authz::Actor,
    sessions: &mut [crate::api::types::SessionPublic],
) -> Result<(), sqlx::Error> {
    let mut ids: Vec<Uuid> = sessions.iter().map(|s| s.room_id).collect();
    ids.sort();
    ids.dedup();
    let codes = visible_codes(db, actor, &ids).await?;
    for s in sessions {
        s.join_code = codes.get(&s.room_id).cloned();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_read_without_case_dash_or_spaces() {
        assert_eq!(normalize_code("k7m2-p9xd").as_deref(), Some("k7m2p9xd"));
        assert_eq!(normalize_code("K7M2P9XD").as_deref(), Some("k7m2p9xd"));
        assert_eq!(normalize_code(" k7m2 p9xd ").as_deref(), Some("k7m2p9xd"));
        assert_eq!(normalize_code("k7m2--p9xd").as_deref(), Some("k7m2p9xd"));
        // Wrong length, letters outside the alphabet, other characters.
        assert_eq!(normalize_code("k7m2-p9x"), None);
        assert_eq!(normalize_code("k7m2-p9xdd"), None);
        assert_eq!(normalize_code("k7m2-p9xl"), None, "no l");
        assert_eq!(normalize_code("i7m2-p9xd"), None, "no i");
        assert_eq!(normalize_code("o7m2-p9x0"), None, "no o or 0");
        assert_eq!(normalize_code("k7m2-p9x1"), None, "no 1");
        assert_eq!(normalize_code("k7m2_p9xd"), None);
        assert_eq!(normalize_code("k7m2-p9xé"), None);
        assert_eq!(normalize_code(""), None);
        assert_eq!(normalize_code(&"a".repeat(100)), None);
    }

    #[test]
    fn display_and_link_use_the_dashed_form() {
        assert_eq!(display("k7m2p9xd"), "k7m2-p9xd");
        assert_eq!(
            url("https://afifa.example/", "k7m2p9xd"),
            "https://afifa.example/j/k7m2-p9xd"
        );
        assert_eq!(
            url("http://localhost:8080", "k7m2p9xd"),
            "http://localhost:8080/j/k7m2-p9xd"
        );
    }

    #[test]
    fn meet_is_in_effect_only_with_a_link_and_the_switch_on() {
        assert!(meet_in_effect(Some(VENUE_MEET), true, true));
        // Mode Meet without a link: the Afifa room.
        assert!(!meet_in_effect(Some(VENUE_MEET), false, true));
        // The admin switch off: the Afifa room.
        assert!(!meet_in_effect(Some(VENUE_MEET), true, false));
        // Afifa-room mode never becomes Meet.
        assert!(!meet_in_effect(Some(VENUE_LIVEKIT), true, true));
        assert!(!meet_in_effect(None, true, true));
        assert!(has_link(Some("https://meet.google.com/abc-defg-hij")));
        assert!(!has_link(Some("  ")));
        assert!(!has_link(None));
    }

    #[test]
    fn mode_in_effect_puts_in_person_first() {
        assert_eq!(
            mode_in_effect(Some("in_person"), Some(VENUE_MEET), true, true),
            Mode::InPerson
        );
        assert_eq!(
            mode_in_effect(Some("online"), Some(VENUE_MEET), true, true),
            Mode::GoogleMeet
        );
        assert_eq!(
            mode_in_effect(Some("online"), Some(VENUE_MEET), false, true),
            Mode::Livekit
        );
        assert_eq!(
            mode_in_effect(None, Some(VENUE_LIVEKIT), true, true),
            Mode::Livekit
        );
        assert_eq!(Mode::GoogleMeet.key(), "google_meet");
        assert_eq!(Mode::InPerson.key(), "in_person");
        assert_eq!(Mode::Livekit.key(), "livekit");
    }
}
