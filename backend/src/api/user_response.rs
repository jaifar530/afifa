// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::types::{UserAdminDetail, UserResponse};
use crate::name_parts::{full_name_or, name_parts_pending, NameParts};

#[derive(sqlx::FromRow)]
struct UserProfileRow {
    id: Uuid,
    name: String,
    email: String,
    role: String,
    profile_completion_pending: bool,
    gender: Option<String>,
    date_of_birth: Option<NaiveDate>,
    country: Option<String>,
    birth_year: Option<i16>,
    country_code: Option<String>,
    phone: Option<String>,
    spoken_languages: Vec<String>,
    qiraat_taught: Vec<String>,
    email_verified_at: Option<DateTime<Utc>>,
    preferred_language: String,
    has_password: bool,
    timezone: Option<String>,
    first_name: Option<String>,
    second_name: Option<String>,
    third_name: Option<String>,
    tribe_name: Option<String>,
    university_code: Option<String>,
}

pub async fn load_user_response(db: &PgPool, user_id: Uuid) -> Result<UserResponse, sqlx::Error> {
    let row = sqlx::query_as::<_, UserProfileRow>(
        "SELECT u.id, u.name, u.email, u.role::text, \
         u.profile_completion_pending, u.gender, u.date_of_birth, u.country, \
         u.birth_year, u.country_code, u.phone, \
         u.spoken_languages, u.qiraat_taught, u.email_verified_at, u.preferred_language, \
         (u.password_hash IS NOT NULL) AS has_password, u.timezone, \
         u.first_name, u.second_name, u.third_name, u.tribe_name, u.university_code \
         FROM users u \
         WHERE u.id = $1",
    )
    .bind(user_id)
    .fetch_one(db)
    .await?;

    let parts = [
        row.first_name.as_deref(),
        row.second_name.as_deref(),
        row.third_name.as_deref(),
        row.tribe_name.as_deref(),
    ];
    let full_name = full_name_or(parts, &row.name);
    let role = crate::authz::Role::parse(&row.role);
    let pending = name_parts_pending(role, parts);
    // AF-019: what this user may do now (matrix and switches); none for a
    // role this build does not know.
    let permissions = match role {
        Some(r) => {
            let settings = crate::authz::RoleSettings::for_role(db, r).await?;
            crate::authz::permission_names(r, &settings)
        }
        None => Vec::new(),
    };
    let supervisor = teacher_supervisor(db, role, row.id).await?;
    let qiraat_required = qiraat_required(db, role, row.id).await?;
    let university = crate::university_email::facts(db, row.id).await?;
    let university_email_required = university.as_ref().is_some_and(|f| f.required());
    let (university_email, university_email_verified_at) = university
        .map(|f| (f.email, f.verified_at))
        .unwrap_or_default();

    Ok(UserResponse {
        id: row.id,
        name: row.name,
        email: row.email,
        role: row.role,
        profile_completion_pending: row.profile_completion_pending,
        gender: row.gender,
        date_of_birth: row.date_of_birth,
        country: row.country,
        birth_year: row.birth_year,
        country_code: row.country_code,
        phone: row.phone,
        spoken_languages: row.spoken_languages,
        qiraat_taught: row.qiraat_taught,
        qiraat_required,
        email_verified: row.email_verified_at.is_some(),
        preferred_language: row.preferred_language,
        has_password: row.has_password,
        timezone: row.timezone,
        first_name: row.first_name,
        second_name: row.second_name,
        third_name: row.third_name,
        tribe_name: row.tribe_name,
        full_name,
        name_parts_pending: pending,
        university_code: row.university_code,
        permissions,
        supervisor,
        university_email_required,
        university_email,
        university_email_verified_at,
    })
}

/// Must this user name at least one qiraa she teaches on her profile? An
/// أميرة and a مشرفة الأميرات always; a مشرفة المنصة (AF-065) only while she
/// is the teacher of an active halaqah; the others are not asked.
pub async fn qiraat_required(
    db: &PgPool,
    role: Option<crate::authz::Role>,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    use crate::authz::Role;
    match role {
        Some(Role::Teacher | Role::Supervisor) => Ok(true),
        Some(Role::PlatformStaff) => {
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rooms WHERE teacher_id = $1 AND is_active)")
                .bind(user_id)
                .fetch_one(db)
                .await
        }
        Some(Role::Admin | Role::Student) | None => Ok(false),
    }
}

/// AF-019 phase 4: `Some(her supervisor or None)` for a teacher, `None` (the
/// key is left out) for the other roles.
async fn teacher_supervisor(
    db: &PgPool,
    role: Option<crate::authz::Role>,
    user_id: Uuid,
) -> Result<Option<Option<crate::api::handlers::supervision::SupervisorRef>>, sqlx::Error> {
    use crate::authz::Role;
    match role {
        Some(Role::Teacher) => Ok(Some(
            crate::api::handlers::supervision::supervisor_of(db, user_id).await?,
        )),
        Some(Role::Admin | Role::PlatformStaff | Role::Supervisor | Role::Student) | None => Ok(None),
    }
}

#[derive(sqlx::FromRow)]
struct UserAdminRow {
    id: Uuid,
    name: String,
    email: String,
    role: String,
    created_at: DateTime<Utc>,
    profile_completion_pending: bool,
    gender: Option<String>,
    date_of_birth: Option<NaiveDate>,
    country: Option<String>,
    birth_year: Option<i16>,
    country_code: Option<String>,
    phone: Option<String>,
    spoken_languages: Vec<String>,
    qiraat_taught: Vec<String>,
    first_name: Option<String>,
    second_name: Option<String>,
    third_name: Option<String>,
    tribe_name: Option<String>,
    university_code: Option<String>,
}

pub async fn load_user_admin_detail(db: &PgPool, user_id: Uuid) -> Result<UserAdminDetail, sqlx::Error> {
    let row = sqlx::query_as::<_, UserAdminRow>(
        "SELECT u.id, u.name, u.email, u.role::text AS role, u.created_at, \
         u.profile_completion_pending, u.gender, u.date_of_birth, \
         u.country, u.birth_year, u.country_code, u.phone, u.spoken_languages, u.qiraat_taught, \
         u.first_name, u.second_name, u.third_name, u.tribe_name, u.university_code \
         FROM users u \
         WHERE u.id = $1",
    )
    .bind(user_id)
    .fetch_one(db)
    .await?;

    let (teaches, supervises): (bool, bool) = sqlx::query_as(&format!(
        "SELECT {}, {} FROM users WHERE id = $1",
        crate::authz::TEACHES_SQL,
        crate::authz::SUPERVISES_SQL,
    ))
    .bind(user_id)
    .fetch_one(db)
    .await?;

    let full_name = full_name_or(
        [
            row.first_name.as_deref(),
            row.second_name.as_deref(),
            row.third_name.as_deref(),
            row.tribe_name.as_deref(),
        ],
        &row.name,
    );

    let supervisor = teacher_supervisor(db, crate::authz::Role::parse(&row.role), row.id).await?;
    let university_email_status = university_email_view(db, row.id).await?;
    Ok(UserAdminDetail {
        id: row.id,
        name: row.name,
        email: row.email,
        role: row.role,
        created_at: row.created_at,
        profile_completion_pending: row.profile_completion_pending,
        gender: row.gender,
        date_of_birth: row.date_of_birth,
        country: row.country,
        birth_year: row.birth_year,
        country_code: row.country_code,
        phone: row.phone,
        spoken_languages: row.spoken_languages,
        qiraat_taught: row.qiraat_taught,
        first_name: row.first_name,
        second_name: row.second_name,
        third_name: row.third_name,
        tribe_name: row.tribe_name,
        full_name,
        university_code: row.university_code,
        supervisor,
        teaches,
        supervises,
        university_email_status,
    })
}

/// AF-024: the university e-mail state of one user for the admin.
async fn university_email_view(
    db: &PgPool,
    user_id: Uuid,
) -> Result<crate::api::types::UniversityEmailAdminView, sqlx::Error> {
    let facts = crate::university_email::facts(db, user_id).await?;
    let Some(f) = facts else {
        return Err(sqlx::Error::RowNotFound);
    };
    let verified_by_name: Option<String> = match f.verified_by {
        Some(id) => sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(db)
            .await?,
        None => None,
    };
    Ok(crate::api::types::UniversityEmailAdminView {
        applies: f.role.is_some_and(crate::authz::university_email_applies),
        required: f.required(),
        email: f.email.clone(),
        verified_at: f.verified_at,
        verified_by: f.verified_by,
        verified_by_name,
        domains: f.domains.clone(),
    })
}

/// AF-017: stores the four checked parts and the derived short `name` in one UPDATE.
pub async fn save_name_parts<'e, E>(db: E, user_id: Uuid, parts: &NameParts) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        "UPDATE users SET first_name = $1, second_name = $2, third_name = $3, tribe_name = $4, \
         name = $5 WHERE id = $6",
    )
    .bind(&parts.first)
    .bind(&parts.second)
    .bind(&parts.third)
    .bind(&parts.tribe)
    .bind(parts.short_name())
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(())
}
