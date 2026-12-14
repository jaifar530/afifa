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
    path.strip_prefix(src_dir())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// Sign-in code that still compares role names as strings: the request's
/// role at sign-up and the "admins never sign in with Google" rule. The
/// number is how many lines with exactly this text may exist.
#[rustfmt::skip]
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
            let allowed = SIGN_IN_ALLOWED
                .iter()
                .any(|(f, l, _)| *f == name && *l == trimmed);
            if allowed {
                *seen.entry((name.clone(), trimmed)).or_default() += 1;
            } else {
                bad.push(format!("{name}:{}: {trimmed}", n + 1));
            }
        }
    }
    for (file, line, max) in SIGN_IN_ALLOWED {
        let n = seen
            .get(&(file.to_string(), line.to_string()))
            .copied()
            .unwrap_or(0);
        if n == 0 {
            bad.push(format!(
                "stale allow-list entry (remove it): {file}: {line}"
            ));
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
#[rustfmt::skip]
const SCOPE_ALLOWED: &[(&str, &str, &str)] = &[
    // The scope is applied by a helper the function calls.
    // (Phase 5: list_rooms now calls authz:: itself, for each item's capabilities.)
    ("api/handlers/recitations.rs", "list_recitations", "push_recitation_list_filters calls authz::push_graded_scope"),
    ("api/handlers/recitations.rs", "reorder_session_plans", "require_session_teacher_or_admin calls authz::may_manage_room"),
    // AF-024 walk fix: the join gate reads only whether the room is a course
    // series and whether the caller herself holds a seat there; it returns no
    // room data and every caller has already chosen the room to join.
    ("api/handlers/university_email.rs", "refuse_if_no_institution", "own-seat check in the join gate; no room data returned"),
    // (Phase 4: room_stats, stats and whats_new now call authz:: in their
    // supervisor arm, so they no longer need an entry.)
    // AF-019 phase 4, supervision: the teacher ids come from a scoped query.
    ("api/handlers/supervision.rs", "card_select", "SELECT text only; callers add push_teachers_scope (authz::push_teacher_in_scope)"),
    ("api/handlers/supervision.rs", "totals_of", "helper; list_teachers passes the ids it read under authz::push_teacher_in_scope"),
    ("api/handlers/supervision.rs", "get_teacher", "card_in_scope checks the teacher first (404 out of scope)"),
    // Helpers whose callers check with authz first.
    ("api/handlers/recitations.rs", "fetch_recitation_public", "helper; callers check the record"),
    ("api/handlers/error_annotations_db.rs", "fetch_recitation_context", "helper; create_annotation checks the grader"),
    ("api/handlers/schedules.rs", "room_teacher_id", "helper; callers check the teacher with authz::may_manage_room"),
    ("api/handlers/share.rs", "room_teacher_id", "helper; the caller checks the teacher with authz::may_manage_room"),
    ("api/handlers/share.rs", "target_exists", "existence check of a link's target"),
    ("api/handlers/enrollments.rs", "enroll_student", "used by join, accept and direct enrolment after their checks"),
    // No answer to the caller: e-mails and background jobs.
    ("api/handlers/enrollments.rs", "notify_pending_enrollment_request", "e-mail to the halaqah's teacher"),
    ("api/handlers/sessions.rs", "notify_session_update", "e-mails to the halaqah's students"),
    // AF-030: reads one room's venue after the caller checked the relation.
    ("google/handlers.rs", "room_venue_answer", "helper; get_room_venue and set_room_venue check the room relation first"),
    // Public by design (a valid link, or the public website feed).
    // (Phase 5: accept_share now calls authz::observes for the live route.)
    ("api/handlers/share.rs", "fetch_halaqah_teaser", "public teaser of a valid link"),
    ("api/handlers/share_card/data.rs", "resolve_public_halaqah", "public share card of a valid link"),
    ("api/handlers/public_halaqat.rs", "list_public_halaqat", "public website feed (listed halaqat only)"),
    ("api/handlers/enrollments.rs", "enrollment_count", "open to every signed-in user (counts only), unchanged"),
    // Admin only, checked by the handler's own require (UsersManage / AdminDashboard).
    ("api/handlers/admin/queries.rs", "*", "admin dashboard queries; the handler requires AdminDashboard"),
    ("api/handlers/users.rs", "delete_user", "counts the target's halaqat; requires UsersManage"),
    // AF-024 phase B.
    ("api/handlers/courses.rs", "totals", "helper of view; every caller requires CoursesManage (authz::require)"),
    // AF-024 phase C.
    ("api/handlers/registration.rs", "choice_select", "SELECT text of «اختاري حلقتك»: every signed-in user sees the confirmed series of the current course (D23); no student data"),
    ("api/handlers/registration.rs", "before_seat", "students only (Permission::RoomJoin); reads the room's course id, the seat rules decide"),
    ("api/handlers/enrollments.rs", "room_course", "reads a room's course id to route to the seat rules; every caller checks its right first"),
    ("api/handlers/series.rs", "delete_series", "locked_series checks the relation (authz::teacher_relation), then series_right"),
    // AF-024 phase E.
    ("api/handlers/change_requests.rs", "decide", "locked_series checks the relation (authz::teacher_relation), then decide_right (Permission::ChangeRequestDecide)"),
    // AF-024 fix pass 1 (finding 18).
    ("api/handlers/places.rs", "update_place", "check_institution checks the caller first; reads only whether a series or a future حلقة uses the place"),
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
        let after = [
            "pub(crate) async fn ",
            "pub async fn ",
            "async fn ",
            "pub(crate) fn ",
            "pub fn ",
            "fn ",
        ]
        .iter()
        .find_map(|p| t.strip_prefix(p));
        if let Some(rest) = after {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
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
                None => bad.push(format!(
                    "{name}: fn {func} reads rooms/recitations without an authz:: call"
                )),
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
