// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::FromRequestParts,
    http::{request::Parts, StatusCode},
};
use uuid::Uuid;

use crate::api::AppState;
use crate::auth::jwt;
use crate::authz::{Actor, Permission, Role, RoleSettings};

/// Authenticated user from `Authorization: Bearer <jwt>` + database lookup.
/// The role is the one in the database (AF-019); the JWT's is never used.
pub struct AuthenticatedUser {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub role: Role,
    /// AF-019 phase 2: the admin's switches for this role, read once for
    /// this request ([`RoleSettings::for_role`]).
    pub settings: RoleSettings,
}

impl AuthenticatedUser {
    /// The id, role and switches, for the `authz` functions.
    pub fn actor(&self) -> Actor {
        Actor {
            id: self.id,
            role: self.role,
            settings: self.settings,
        }
    }

    /// [`crate::authz::allows`] with the switches in force.
    pub fn can(&self, p: Permission) -> bool {
        crate::authz::allows(self.role, p, &self.settings)
    }
}

impl FromRequestParts<AppState> for AuthenticatedUser {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let auth_str = auth_header.to_str().map_err(|_| StatusCode::UNAUTHORIZED)?;
        let token = auth_str
            .strip_prefix("Bearer ")
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let claims = jwt::verify_token(token, &state.config.jwt_secret)
            .map_err(|_| StatusCode::UNAUTHORIZED)?;

        let row: (Uuid, String, String, String) = sqlx::query_as(
            "SELECT id, name, email, role::text FROM users WHERE id = $1",
        )
        .bind(claims.sub)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

        // AF-019: a role this build does not know cannot act at all.
        let role = Role::parse(&row.3).ok_or(StatusCode::UNAUTHORIZED)?;
        // AF-019 phase 2: one small query, for the roles a switch narrows.
        let settings = RoleSettings::for_role(&state.db, role)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        Ok(AuthenticatedUser {
            id: row.0,
            name: row.1,
            email: row.2,
            role,
            settings,
        })
    }
}

/// Client address for sign-up limits: a valid `X-Real-IP` header (Caddy sets it
/// in production), otherwise the TCP peer from connect info.
pub struct ClientIp(pub std::net::IpAddr);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .map(|c| c.0);
        Ok(ClientIp(crate::registration::client_ip(&parts.headers, peer)))
    }
}
