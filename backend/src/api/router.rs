// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::DefaultBodyLimit,
    handler::Handler,
    http::{header, HeaderValue, Method},
    routing::{delete, get, post, put},
    Router,
};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::trace::TraceLayer;

use super::handlers;
use super::ws;
use super::AppState;

/// CORS for the public halaqat feed: only the origins in `WEBSITE_ORIGINS`,
/// read-only. Invalid origin strings are skipped.
pub fn website_cors(origins: &[String]) -> CorsLayer {
    let list: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(list))
        .allow_methods([Method::GET, Method::OPTIONS])
        .vary([header::ORIGIN])
}

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    // The public feed has its own CORS policy, so it is a separate router.
    let website = Router::new()
        .route(
            "/api/public/halaqat",
            get(handlers::public_halaqat::list_public_halaqat),
        )
        .route(
            "/api/public/halaqat/{id}",
            get(handlers::public_halaqat::get_public_halaqah),
        )
        .with_state(state.clone())
        .layer(website_cors(&state.config.website_origins));

    Router::new()
        .route(
            "/health",
            get(|| async { "بسم الله — Al-Maqraa is running" }),
        )
        .route("/s/{token}", get(handlers::share::share_landing))
        .route("/s/{token}/card.png", get(handlers::share_card::share_card_png))
        .route("/s/{token}/ics", get(handlers::share::share_ics))
        .route("/api/auth/register", post(handlers::auth::register))
        .route("/api/auth/login", post(handlers::auth::login))
        .route("/api/auth/google", post(handlers::auth::google_auth))
        .route("/api/config", get(handlers::auth::public_config))
        .route("/api/support-contact", get(handlers::app_settings::public_support_contact))
        .route("/api/auth/verify-email", post(handlers::auth::verify_email))
        .route(
            "/api/auth/resend-verification",
            post(handlers::auth::resend_verification),
        )
        .route("/api/auth/password/forgot", post(handlers::auth::forgot_password))
        .route("/api/auth/password/reset", post(handlers::auth::reset_password))
        .route(
            "/api/auth/me",
            get(handlers::auth::me).put(handlers::auth::update_profile),
        )
        .route("/api/auth/profile", put(handlers::auth::update_auth_profile))
        .route("/api/me/whats-new", get(handlers::auth::whats_new))
        .route("/api/me/guidance", get(handlers::guidance::my_guidance))
        .route("/api/auth/password", put(handlers::auth::change_password))
        .route("/api/profile", put(handlers::profile::complete_profile))
        .route("/api/profile/name", put(handlers::profile::update_name_parts))
        // AF-024 phase A: the university e-mail step.
        .route("/api/me/university-email", get(handlers::university_email::my_status))
        .route(
            "/api/me/university-email/code",
            post(handlers::university_email::request_code),
        )
        .route(
            "/api/me/university-email/verify",
            post(handlers::university_email::verify_code),
        )
        .route(
            "/api/admin/users/{id}/university-email/verify",
            post(handlers::university_email::admin_verify),
        )
        // AF-024 fix pass 1 (finding 4): the admin changes a user's institution.
        .route(
            "/api/admin/users/{id}/institution",
            put(handlers::university_email::admin_set_institution),
        )
        .route(
            "/api/notification-preferences",
            get(handlers::notification_prefs::get_preferences)
                .put(handlers::notification_prefs::put_preferences),
        )
        .route(
            "/api/notification-preferences/token",
            get(handlers::notification_prefs::get_preferences_by_token)
                .put(handlers::notification_prefs::put_preferences_by_token),
        )
        .route(
            "/api/quran/recitations/{recitation_id}/by_chapter/{chapter}",
            get(handlers::qf::get_chapter_audio),
        )
        .route("/api/users/stats", get(handlers::users::stats))
        .route("/api/admin/dashboard", get(handlers::admin::dashboard))
        .route("/api/admin/funnel", get(handlers::admin::funnel))
        .route(
            "/api/admin/settings",
            get(handlers::app_settings::get_settings).put(handlers::app_settings::put_settings),
        )
        // AF-019 phase 2: read only (no route updates or deletes audit rows).
        .route("/api/admin/audit-log", get(handlers::audit_log::list_audit_log))
        .route(
            "/api/admin/role-settings",
            get(handlers::role_settings::get_role_settings)
                .put(handlers::role_settings::put_role_setting),
        )
        .route("/api/admin/staff", post(handlers::staff::invite_staff))
        .route("/api/admin/users/{id}/role", put(handlers::users::change_role))
        // AF-019 phase 4: supervision.
        .route("/api/admin/supervision", get(handlers::supervision::board))
        .route(
            "/api/admin/supervision/{teacher_id}",
            put(handlers::supervision::assign),
        )
        .route(
            "/api/supervision/teachers",
            get(handlers::supervision::list_teachers),
        )
        .route(
            "/api/supervision/teachers/{teacher_id}",
            get(handlers::supervision::get_teacher),
        )
        .route(
            "/api/supervision/teachers/{teacher_id}/students",
            get(handlers::supervision::teacher_students),
        )
        // AF-023: institutions (admin) and the public list (no sign-in).
        .route(
            "/api/admin/institutions",
            get(handlers::institutions::list_admin).post(handlers::institutions::create),
        )
        .route(
            "/api/admin/institutions/{code}",
            put(handlers::institutions::update).delete(handlers::institutions::delete),
        )
        .route("/api/institutions", get(handlers::institutions::list_public))
        // AF-042: help videos (signed in; the public list without sign-in;
        // the catalogue behind operations_settings).
        .route("/api/help/videos", get(handlers::help_videos::list_mine))
        .route("/api/help/videos/public", get(handlers::help_videos::list_public))
        .route("/api/help/videos/public/{id}/media", get(handlers::help_videos::public_media_links))
        .route("/api/help/videos/{id}/media", get(handlers::help_videos::media_links))
        // The file itself, by signed link (the video element sends no header).
        .route("/api/help/media/{id}/{kind}", get(handlers::help_videos::stream))
        .route(
            "/api/help/videos/{id}/watched",
            put(handlers::help_videos::set_watched).delete(handlers::help_videos::clear_watched),
        )
        .route(
            "/api/admin/help-videos",
            get(handlers::help_videos::list_admin).post(handlers::help_videos::create),
        )
        .route("/api/admin/help-videos/import", post(handlers::help_videos::import))
        // AF-066: a fixed segment, matched before `{id}` (axum prefers static paths).
        .route("/api/admin/help-videos/watchers", get(handlers::help_videos::watchers))
        .route("/api/admin/help-videos/{id}/media", get(handlers::help_videos::admin_media_links))
        .route(
            "/api/admin/help-videos/{id}",
            put(handlers::help_videos::update).delete(handlers::help_videos::delete),
        )
        .route(
            "/api/product-events",
            post(handlers::product_events::track_client_event),
        )
        .route(
            "/api/users",
            get(handlers::users::list_users).post(handlers::users::create_user),
        )
        .route(
            "/api/users/{id}",
            get(handlers::users::get_user)
                .put(handlers::users::update_user)
                .delete(handlers::users::delete_user),
        )
        // AF-062: what the delete dialog shows (her rooms, the choices).
        .route(
            "/api/users/{id}/delete-preview",
            get(handlers::users::delete_preview),
        )
        .route(
            "/api/users/{id}/send-session-guide",
            post(handlers::users::send_session_guide),
        )
        .route(
            "/api/users/{id}/send-profile-reminder",
            post(handlers::users::send_profile_reminder),
        )
        .route(
            "/api/users/{id}/preview-custom-email",
            post(handlers::users::preview_custom_email),
        )
        .route(
            "/api/users/{id}/send-custom-email",
            post(handlers::users::send_custom_email),
        )
        .route(
            "/api/users/{id}/notifications",
            get(handlers::users::list_user_notifications),
        )
        .route(
            "/api/users/{id}/notifications/{notification_id}/resend",
            post(handlers::users::resend_user_notification),
        )
        .route(
            "/api/students/{student_id}/recitations",
            get(handlers::recitations::list_by_student),
        )
        .route(
            "/api/students/{student_id}/progress",
            get(handlers::recitations::student_progress),
        )
        .route("/api/students", get(handlers::enrollments::list_students))
        .route("/api/recitations/stats", get(handlers::recitations::stats))
        .route(
            "/api/recitations",
            get(handlers::recitations::list_recitations)
                .post(handlers::recitations::create_recitation),
        )
        .route(
            "/api/recitations/{id}",
            get(handlers::recitations::get_recitation)
                .put(handlers::recitations::update_recitation)
                .delete(handlers::recitations::delete_recitation),
        )
        .route(
            "/api/recitations/{id}/start",
            post(handlers::recitations::start_plan),
        )
        .route(
            "/api/recitations/{id}/pause",
            post(handlers::recitations::pause_plan),
        )
        .route(
            "/api/recitations/{id}/skip",
            post(handlers::recitations::skip_plan),
        )
        .route(
            "/api/recitations/{id}/reopen",
            post(handlers::recitations::reopen_plan),
        )
        .route(
            "/api/recitations/{id}/complete",
            post(handlers::recitations::complete_plan),
        )
        .route(
            "/api/error-annotations/summary",
            get(handlers::error_annotations::annotation_summary),
        )
        .route(
            "/api/error-annotations",
            get(handlers::error_annotations::list_annotations)
                .post(handlers::error_annotations::create_annotation),
        )
        .route(
            "/api/error-annotations/{id}",
            delete(handlers::error_annotations::delete_annotation),
        )
        .route("/api/rooms/stats", get(handlers::rooms::room_stats))
        .route("/api/teachers", get(handlers::rooms::list_teachers))
        .route(
            "/api/rooms/{room_id}/enrollments/count",
            get(handlers::enrollments::enrollment_count),
        )
        .route(
            "/api/rooms/{room_id}/join",
            post(handlers::enrollments::join_room),
        )
        .route(
            "/api/rooms/{room_id}/my-enrollment",
            get(handlers::enrollments::my_enrollment)
                .delete(handlers::enrollments::cancel_my_enrollment),
        )
        .route(
            "/api/rooms/{room_id}/enrollments/pending",
            get(handlers::enrollments::list_pending_enrollments),
        )
        .route(
            "/api/rooms/{room_id}/enrollments/{enrollment_id}/approve",
            put(handlers::enrollments::approve_enrollment),
        )
        .route(
            "/api/rooms/{room_id}/enrollments/{enrollment_id}/reject",
            put(handlers::enrollments::reject_enrollment),
        )
        .route(
            "/api/rooms/{room_id}/enrollments/{enrollment_id}",
            axum::routing::delete(handlers::enrollments::delete_enrollment),
        )
        .route(
            "/api/rooms/{room_id}/enrollments/{enrollment_id}/move",
            post(handlers::enrollments::move_enrollment),
        )
        .route(
            "/api/rooms/{room_id}/enrollments",
            get(handlers::enrollments::list_enrollments)
                .post(handlers::enrollments::create_enrollment),
        )
        .route(
            "/api/rooms/{room_id}/sessions",
            get(handlers::sessions::list_for_room),
        )
        .route(
            "/api/rooms/{room_id}/schedules",
            get(handlers::schedules::list_schedules),
        )
        .route(
            "/api/schedules/batch",
            post(handlers::schedules::create_batch_schedules),
        )
        .route(
            "/api/schedules/generate",
            post(handlers::schedules::generate_sessions),
        )
        .route("/api/schedules", post(handlers::schedules::create_schedule))
        .route(
            "/api/schedules/{id}",
            put(handlers::schedules::update_schedule).delete(handlers::schedules::delete_schedule),
        )
        .route(
            "/api/sessions/stats",
            get(handlers::sessions::session_stats),
        )
        .route("/api/sessions/upcoming", get(handlers::sessions::upcoming))
        .route(
            "/api/sessions/live-public",
            get(handlers::sessions::list_live_public_sessions),
        )
        .route(
            "/api/sessions/instant",
            post(handlers::sessions::create_instant_session),
        )
        .route(
            "/api/sessions/group/{group_id}",
            delete(handlers::sessions::delete_recurrence_group),
        )
        .route(
            "/api/sessions",
            get(handlers::sessions::list_sessions).post(handlers::sessions::create_session),
        )
        .route(
            "/api/sessions/{id}",
            get(handlers::sessions::get_session)
                .put(handlers::sessions::update_session)
                .delete(handlers::sessions::delete_session),
        )
        .route(
            "/api/sessions/{id}/ics",
            get(handlers::sessions::session_ics),
        )
        .route(
            "/api/sessions/{id}/attendance",
            put(handlers::sessions::update_attendance),
        )
        .route(
            "/api/sessions/{id}/plans/reorder",
            put(handlers::recitations::reorder_session_plans),
        )
        .route(
            "/api/sessions/{id}/strokes",
            get(handlers::session_strokes::list_session_strokes),
        )
        .route(
            "/api/rooms",
            get(handlers::rooms::list_rooms).post(handlers::rooms::create_room),
        )
        .route(
            "/api/rooms/{id}",
            get(handlers::rooms::get_room)
                .put(handlers::rooms::update_room)
                .delete(handlers::rooms::delete_room),
        )
        .route(
            "/api/rooms/{id}/permanent",
            delete(handlers::rooms::purge_room),
        )
        .route(
            "/api/rooms/{id}/setup-complete",
            put(handlers::rooms::complete_room_setup),
        )
        .route(
            "/api/rooms/{id}/student-memory",
            get(handlers::rooms::student_memory),
        )
        .route(
            "/api/admin/rooms/{id}/website-listing",
            put(handlers::public_halaqat::set_website_listing),
        )
        .route(
            "/api/ws/session/{session_id}",
            get(ws::signaling::ws_session_handler),
        )
        .route("/api/livekit/token", post(handlers::livekit::mint_token))
        .route(
            "/api/rooms/{room_id}/invites",
            post(handlers::share::send_room_invites),
        )
        .route(
            "/api/share-links",
            get(handlers::share::list_links).post(handlers::share::create_link),
        )
        .route(
            "/api/share-links/{id}",
            delete(handlers::share::revoke_link),
        )
        .route(
            "/api/share-links/{id}/resend",
            post(handlers::share::resend_invite),
        )
        .route(
            "/api/public/share/{token}",
            get(handlers::share::resolve_public),
        )
        .route(
            "/api/share-links/{token}/accept",
            post(handlers::share::accept_share),
        )
        // AF-024 phase B: المقررات, series, places, titles.
        .route(
            "/api/admin/courses",
            get(handlers::courses::list_courses).post(handlers::courses::create_course),
        )
        .route(
            "/api/admin/courses/{id}",
            get(handlers::courses::get_course)
                .put(handlers::courses::update_course)
                .delete(handlers::courses::delete_course),
        )
        .route("/api/admin/courses/{id}/publish", post(handlers::courses::publish_course))
        .route("/api/admin/courses/{id}/archive", post(handlers::courses::archive_course))
        .route("/api/admin/courses/{id}/unarchive", post(handlers::courses::unarchive_course))
        .route("/api/admin/courses/{id}/clone", post(handlers::courses::clone_course))
        .route("/api/admin/courses/{id}/teachers", get(handlers::courses::course_teachers))
        .route("/api/admin/courses/{id}/invitations", post(handlers::courses::send_invitations))
        .route(
            "/api/admin/courses/{id}/schedule-change/preview",
            post(handlers::courses::preview_schedule_change),
        )
        .route(
            "/api/admin/courses/{id}/schedule-change/apply",
            post(handlers::courses::apply_schedule_change),
        )
        .route("/api/courses/current", get(handlers::courses::current_course))
        // AF-046: several مقررات in one year (years, open courses, settings).
        .route("/api/courses/open", get(handlers::courses::open_courses))
        .route("/api/courses/{course_id}/series-choice", get(handlers::registration::course_series_choice))
        .route("/api/admin/academic-years", get(handlers::courses::list_years).post(handlers::courses::create_year))
        .route("/api/admin/academic-years/{id}", put(handlers::courses::rename_year))
        .route("/api/admin/academic-years/{id}/copy", post(handlers::courses::copy_year))
        .route("/api/admin/academic-years/{id}/archive", post(handlers::courses::archive_year))
        .route("/api/admin/academic-years/{id}/merge", post(handlers::courses::merge_year))
        .route("/api/series/approvals", get(handlers::series::list_approvals))
        .route("/api/series/{id}/approval", post(handlers::series::decide_approval))
        .route("/api/supervision/series-overview", get(handlers::supervision::series_overview))
        .route(
            "/api/admin/course-settings",
            get(handlers::course_settings::get_course_settings).put(handlers::course_settings::put_course_settings),
        )
        // AF-024 phase C: «اختاري حلقتك» and the student's seat.
        .route("/api/courses/current/series-choice", get(handlers::registration::series_choice))
        .route("/api/series/{id}/subscribe", post(handlers::registration::subscribe))
        .route("/api/series/{id}/switch", post(handlers::registration::switch))
        .route("/api/series/{id}/leave", post(handlers::registration::leave))
        .route("/api/courses/{course_id}/series", get(handlers::series::list_series).post(handlers::series::create_series))
        .route("/api/courses/{course_id}/series/preview", post(handlers::series::preview_series))
        .route(
            "/api/series/{id}",
            put(handlers::series::update_series).delete(handlers::series::delete_series),
        )
        .route("/api/series/{id}/confirm", post(handlers::series::confirm_series))
        .route("/api/series/{id}/capacity", put(handlers::series::update_capacity))
        .route("/api/series/{id}/place", put(handlers::series::change_series_place))
        .route("/api/series/{id}/sessions", get(handlers::series::list_series_sessions))
        .route("/api/series/{id}/titles", put(handlers::series::update_titles))
        .route("/api/sessions/{id}/title", put(handlers::series::update_session_title))
        .route("/api/sessions/{id}/place", put(handlers::series::change_session_place))
        // AF-024 phase D: attendance (C4), the lists, the banners, the in-app list.
        .route(
            "/api/sessions/{id}/attendance-sheet",
            get(handlers::attendance::get_sheet).put(handlers::attendance::save_sheet),
        )
        .route(
            "/api/sessions/{id}/attendance-sheet/not-held",
            post(handlers::attendance::not_held),
        )
        .route("/api/sessions/{id}/join-hits", get(handlers::attendance::join_hits))
        .route("/api/attendance/open", get(handlers::attendance::open_list))
        .route("/api/attendance/overview", get(handlers::attendance::overview))
        .route("/api/me/teaching-reminders", get(handlers::attendance::my_teaching_reminders))
        // AF-024 phase E: change requests.
        .route("/api/sessions/{id}/change-requests", post(handlers::change_requests::create_for_session))
        .route("/api/series/{id}/change-requests", post(handlers::change_requests::create_for_series))
        .route("/api/change-requests", get(handlers::change_requests::list_to_decide))
        .route("/api/change-requests/{id}/withdraw", post(handlers::change_requests::withdraw))
        .route("/api/change-requests/{id}/approve", post(handlers::change_requests::approve))
        .route("/api/change-requests/{id}/reject", post(handlers::change_requests::reject))
        .route("/api/change-requests/{id}/preview", get(handlers::change_requests::preview))
        .route("/api/me/change-requests", get(handlers::change_requests::my_requests))
        .route("/api/me/notifications", get(handlers::attendance::my_notifications))
        .route("/api/me/notifications/unread", get(handlers::attendance::my_unread))
        .route("/api/me/notifications/read-all", post(handlers::attendance::mark_all_read))
        .route("/api/me/notifications/{id}/read", post(handlers::attendance::mark_read))
        .route(
            "/api/places",
            get(handlers::places::list_places).post(handlers::places::create_place),
        )
        .route(
            "/api/places/{id}",
            put(handlers::places::update_place).delete(handlers::places::delete_place),
        )
        // AF-018: certificates (templates, images, previews).
        .route(
            "/api/certificate-fonts",
            get(handlers::certificates::templates::list_fonts),
        )
        .route(
            "/api/certificate-assets",
            get(handlers::certificates::assets::list_assets).post(
                handlers::certificates::assets::upload_asset.layer(DefaultBodyLimit::max(
                    crate::certificates::assets::UPLOAD_BODY_LIMIT,
                )),
            ),
        )
        .route(
            "/api/certificate-assets/{id}",
            get(handlers::certificates::assets::get_asset)
                .delete(handlers::certificates::assets::delete_asset),
        )
        .route(
            "/api/certificate-templates",
            get(handlers::certificates::templates::list_templates)
                .post(handlers::certificates::templates::create_template),
        )
        .route(
            "/api/certificate-templates/from-starter",
            post(handlers::certificates::templates::from_starter),
        )
        .route(
            "/api/certificate-templates/preview",
            post(handlers::certificates::templates::preview),
        )
        .route(
            "/api/certificate-templates/{id}",
            get(handlers::certificates::templates::get_template)
                .put(handlers::certificates::templates::save_template)
                .delete(handlers::certificates::templates::delete_template),
        )
        .route(
            "/api/certificate-templates/{id}/publish",
            post(handlers::certificates::templates::publish_template),
        )
        .route(
            "/api/certificate-templates/{id}/archive",
            post(handlers::certificates::templates::archive_template),
        )
        .route(
            "/api/certificate-templates/{id}/duplicate",
            post(handlers::certificates::templates::duplicate_template),
        )
        .route(
            "/api/certificate-templates/{id}/preview.pdf",
            get(handlers::certificates::templates::preview_pdf),
        )
        .route(
            "/api/certificate-templates/{id}/thumb.png",
            get(handlers::certificates::templates::template_thumb),
        )
        // AF-018: issuing, lists and downloads.
        .route(
            "/api/certificates",
            get(handlers::certificates::issue::list_certificates)
                .post(handlers::certificates::issue::issue_certificates),
        )
        .route(
            "/api/certificates/issue-candidates",
            get(handlers::certificates::issue::issue_candidates),
        )
        .route(
            "/api/certificates/preview",
            post(handlers::certificates::issue::issue_preview),
        )
        .route(
            "/api/certificates/mine",
            get(handlers::certificates::issue::my_certificates),
        )
        .route(
            "/api/certificates/mine/seen",
            post(handlers::certificates::issue::mark_mine_seen),
        )
        // AF-047: «التسليم», handing certificates over to their students.
        .route(
            "/api/certificates/release",
            post(handlers::certificates::release::release_certificates),
        )
        .route(
            "/api/certificates/{id}/file.pdf",
            get(handlers::certificates::files::certificate_pdf),
        )
        .route(
            "/api/certificates/{id}/file.png",
            get(handlers::certificates::files::certificate_png),
        )
        .route(
            "/api/certificates/{id}/thumb.png",
            get(handlers::certificates::files::certificate_thumb),
        )
        .route(
            "/api/certificates/{id}/revoke",
            post(handlers::certificates::issue::revoke_certificate),
        )
        .route(
            "/api/certificates/{id}/reissue",
            post(handlers::certificates::issue::reissue_certificate),
        )
        // AF-018: public verification (rate limited, never indexed).
        .route(
            "/api/public/certificates/{serial}",
            get(handlers::certificates::public::verify_certificate),
        )
        // AF-007/008: session recordings (one block, see handlers::recordings).
        .route(
            "/api/sessions/{id}/recording/start",
            post(handlers::recordings::start),
        )
        .route(
            "/api/sessions/{id}/recording/stop",
            post(handlers::recordings::stop),
        )
        .route(
            "/api/sessions/{id}/recording",
            get(handlers::recordings::current),
        )
        .route(
            "/api/sessions/{id}/recordings",
            get(handlers::recordings::list),
        )
        .route(
            "/api/recordings/{id}/link",
            get(handlers::recordings::link),
        )
        .route(
            "/api/recordings/{id}",
            axum::routing::patch(handlers::recordings::update)
                .delete(handlers::recordings::remove),
        )
        .route(
            "/api/admin/recordings/usage",
            get(handlers::recordings::usage),
        )
        .merge(crate::google::routes())
        .merge(handlers::meet_attendance::routes())
        .merge(handlers::join_link::routes())
        .with_state(state)
        .layer(cors)
        .merge(website)
        .layer(TraceLayer::new_for_http())
}
