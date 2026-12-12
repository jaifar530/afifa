// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-019 phase 1 (T-LINT): keeps authorisation in `backend/src/authz/`.
//!
//! 1. No role is compared as a string outside `authz/`: no `role == "`,
//!    `role != "` or `role.as_str()` anywhere in `src/` except the sign-in code
//!    of `api/handlers/auth.rs` (listed line by line below, with a count).
//! 2. Every handler function that reads `FROM rooms` or `FROM recitations`
//!    either calls into `authz::` or is on the allow-list below, with the reason.
//!    A new query on those tables must use a scope call or be added here on
//!    purpose. Stale entries fail too, so the list stays true.
//!
//! Pure file reading: no database needed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `src/`-relative path with forward slashes.
fn rel(path: &Path) -> String {
    path.strip_prefix(src_dir()).unwrap().to_string_lossy().replace('\\', "/")
}

/// Sign-in code that still compares role names as strings: the request's
/// role at sign-up and the "admins never sign in with Google" rule. The
/// number is how many lines with exactly this text may exist.
const SIGN_IN_ALLOWED: &[(&str, &str, usize)] = &[
    (
        "api/handlers/auth.rs",
        "let role_without_password = crate::config::USER_ROLES.contains(&req.role.as_str())",
        1,
    ),
    ("api/handlers/auth.rs", "let role = match req.role.as_str() {", 1),
    ("api/handlers/auth.rs", "(Some(acc), _) if acc.role == \"admin\" => Err(\"admin_password_only\"),", 1),
    ("api/handlers/auth.rs", "(None, Some(acc)) if acc.role == \"admin\" => Err(\"admin_password_only\"),", 1),
    ("api/handlers/auth.rs", "Some(role.as_str()),", 1),
];

const FORBIDDEN_PATTERNS: &[&str] = &["role == \"", "role != \"", "role.as_str()"];

#[test]
fn t_lint_no_string_role_comparisons_outside_authz() {
    let mut files = Vec::new();
    rust_files(&src_dir(), &mut files);
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut bad = Vec::new();
    for path in &files {
        let name = rel(path);
        if name.starts_with("authz/") {
            continue;
        }
        let text = std::fs::read_to_string(path).unwrap();
        for (n, line) in text.lines().enumerate() {
            if !FORBIDDEN_PATTERNS.iter().any(|p| line.contains(p)) {
                continue;
            }
            let trimmed = line.trim().to_string();
            let allowed = SIGN_IN_ALLOWED.iter().any(|(f, l, _)| *f == name && *l == trimmed);
            if allowed {
                *seen.entry((name.clone(), trimmed)).or_default() += 1;
            } else {
                bad.push(format!("{name}:{}: {trimmed}", n + 1));
            }
        }
    }
    for (file, line, max) in SIGN_IN_ALLOWED {
        let n = seen.get(&(file.to_string(), line.to_string())).copied().unwrap_or(0);
        if n == 0 {
            bad.push(format!("stale allow-list entry (remove it): {file}: {line}"));
        } else if n > *max {
            bad.push(format!("{file}: `{line}` appears {n} times, allowed {max}"));
        }
    }
    assert!(
        bad.is_empty(),
        "role compared as a string outside authz/ (use authz::Role, allows(), the room relation or a scope):\n{}",
        bad.join("\n")
    );
}

/// Handler functions that read `rooms` / `recitations` without an `authz::`
/// call, and why that is safe. Key: (file under src/, function name).
const SCOPE_ALLOWED: &[(&str, &str, &str)] = &[
    ("api/handlers/rooms.rs", "fetch_first_session", "helper; its callers have checked the halaqah"),
    ("api/handlers/rooms.rs", "fetch_primary_share_token", "helper; its callers have checked the halaqah"),
    ("api/handlers/rooms.rs", "room_stats", "per-role figures; the arms follow the role (study 6.4 widens them in phase 4)"),
    ("api/handlers/rooms.rs", "create_room", "reads the halaqah it has just created; the role was checked first"),
    ("api/handlers/rooms.rs", "update_room", "re-reads the halaqah after the authz check"),
    ("api/handlers/rooms.rs", "purge_room", "deletes after the authz check"),
    ("api/handlers/enrollments.rs", "enroll_student", "used by join, accept and direct enrolment after their checks"),
    ("api/handlers/enrollments.rs", "notify_pending_enrollment_request", "e-mail to the halaqah's teacher; no answer to the caller"),
    ("api/handlers/enrollments.rs", "enrollment_count", "open to every signed-in user (counts only), unchanged"),
    ("api/handlers/enrollments.rs", "approve_enrollment", "reads capacity after the authz check"),
    ("api/handlers/sessions.rs", "auto_create_private_halaqah", "creates the caller's own halaqah"),
    ("api/handlers/sessions.rs", "create_session", "reads the time zone of the halaqah it just checked or created"),
    ("api/handlers/sessions.rs", "update_attendance", "reads the time zone after the authz check"),
    ("api/handlers/sessions.rs", "create_instant_session", "the caller's own halaqat, after the authz check"),
    ("api/handlers/recitations.rs", "fetch_recitation_public", "helper; callers check the record"),
    ("api/handlers/recitations.rs", "create_recitation", "reads the riwaya after the authz check"),
    ("api/handlers/recitations.rs", "top_surahs", "helper; the caller passes the scope"),
    ("api/handlers/recitations.rs", "stats", "per-role figures; the arms follow the role"),
    ("api/handlers/share.rs", "room_teacher_id", "helper; the caller checks the result with authz"),
    ("api/handlers/share.rs", "target_exists", "existence check only"),
    ("api/handlers/share.rs", "accept_share", "a valid link is the permission; joining is checked with authz"),
    ("api/handlers/share.rs", "resolve_public", "a valid link is the permission (public preview)"),
    ("api/handlers/share.rs", "share_landing", "a valid link is the permission (public page)"),
    ("api/handlers/share.rs", "share_ics", "a valid link is the permission (public calendar file)"),
    ("api/handlers/share.rs", "ensure_halaqah_share_link", "helper; the caller owns the halaqah"),
    ("api/handlers/share.rs", "load_room_invite_context", "helper; the caller checked the halaqah"),
    ("api/handlers/share_html.rs", "load_halaqah_preview", "public share page of a valid link"),
    ("api/handlers/share_card/data.rs", "load_card_data", "public share card of a valid link"),
    ("api/handlers/public_halaqat.rs", "list_public_halaqat", "public website feed (listed halaqat only)"),
    ("api/handlers/public_halaqat.rs", "get_public_halaqah", "public website feed (listed halaqat only)"),
    ("api/handlers/admin/queries.rs", "*", "admin dashboard queries; the handler checks AdminDashboard"),
    ("api/handlers/auth.rs", "whats_new", "per-role figures; the arms follow the role"),
    ("api/handlers/users.rs", "delete_user", "counts the target's halaqat (admin only)"),
    ("api/handlers/users.rs", "check_role_change", "counts the target's halaqat (admin only)"),
    ("google/handlers.rs", "set_room_venue", "updates after the authz check"),
];

/// Files whose functions answer requests.
fn is_handler_file(name: &str) -> bool {
    name.starts_with("api/handlers/") || name.starts_with("api/ws/") || name == "google/handlers.rs"
}

/// Splits a file into (function name, body) at each `fn` line.
fn functions(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let t = line.trim_start();
        let after = ["pub(crate) async fn ", "pub async fn ", "async fn ", "pub(crate) fn ", "pub fn ", "fn "]
            .iter()
            .find_map(|p| t.strip_prefix(p));
        if let Some(rest) = after {
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            out.push((name, String::new()));
        }
        if let Some(last) = out.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    out
}

#[test]
fn t_lint_room_and_record_queries_use_a_scope() {
    let mut files = Vec::new();
    rust_files(&src_dir(), &mut files);
    let mut bad = Vec::new();
    let mut used = vec![false; SCOPE_ALLOWED.len()];
    for path in &files {
        let name = rel(path);
        if !is_handler_file(&name) {
            continue;
        }
        let text = std::fs::read_to_string(path).unwrap();
        // Unit tests at the end of a file are not handlers.
        let text = text.split("#[cfg(test)]").next().unwrap_or("");
        for (func, body) in functions(text) {
            let reads = body.contains("FROM rooms") || body.contains("FROM recitations");
            if !reads || body.contains("authz::") {
                continue;
            }
            let hit = SCOPE_ALLOWED
                .iter()
                .position(|(f, n, _)| *f == name && (*n == func || *n == "*"));
            match hit {
                Some(i) => used[i] = true,
                None => bad.push(format!("{name}: fn {func} reads rooms/recitations without an authz:: call")),
            }
        }
    }
    for (i, (f, n, _)) in SCOPE_ALLOWED.iter().enumerate() {
        if !used[i] {
            bad.push(format!("stale allow-list entry (remove it): {f}: {n}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
