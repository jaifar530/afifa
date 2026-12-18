// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

pub mod budget;
pub mod course_jobs;
mod format;
mod onboarding;
pub mod preferences;
mod provider;
mod queue;
pub mod reminders;
mod scheduler;
mod session_summary;
mod surah_names;
mod templates;
mod worker;

pub use format::{
    format_session_time, format_session_time_dual, grade_label, recitation_ref, role_label,
};
pub use onboarding::spawn_onboarding_emails;
pub use provider::build_provider;
pub use queue::{enqueue, enqueue_in_tx, enqueue_in_tx_returning_id, enqueue_in_tx_until};
pub use scheduler::{run_jobs, spawn_scheduler, JobReport};
pub use session_summary::enqueue_session_summaries;
pub use surah_names::{surah_name_en, surah_name_plain_ar};
pub use templates::{join_sentence, render, TemplateVars};
#[cfg(test)]
pub(crate) use templates::af053_banned_word;
pub use worker::spawn_worker;

/// A background job that would queue more than this many emails in one run is
/// skipped (and logged): a safety net against a bug or bad data mailing
/// everyone. Same limit as the production backend. The AF-024 course jobs
/// (`course_jobs`) instead handle at most this many rows a run, oldest first
/// (fix pass 1, finding 3).
pub const JOB_ENQUEUE_CAP: usize = 1000;

/// True (and logs a warning) when `count` items exceed [`JOB_ENQUEUE_CAP`].
pub fn job_over_cap(job: &str, count: usize) -> bool {
    job_over_cap_with(job, count, JOB_ENQUEUE_CAP)
}

fn job_over_cap_with(job: &str, count: usize, cap: usize) -> bool {
    if count > cap {
        tracing::warn!(job, count, cap, "job enqueue cap exceeded; skipping run");
        true
    } else {
        false
    }
}

#[cfg(test)]
mod job_cap_tests {
    use super::*;

    #[test]
    fn cap_is_inclusive_of_1000() {
        assert_eq!(JOB_ENQUEUE_CAP, 1000);
        assert!(!job_over_cap("t", 0));
        assert!(!job_over_cap("t", 1000));
        assert!(job_over_cap("t", 1001));
        assert!(job_over_cap_with("t", 3, 2));
    }
}
