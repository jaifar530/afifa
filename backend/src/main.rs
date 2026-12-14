// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use anyhow::Result;
use clap::{Parser, Subcommand};
use uuid::Uuid;

use maqraa::api::router::build_router;
use maqraa::audit;
use maqraa::auth::password::hash_password;
use maqraa::config::AppConfig;
use maqraa::db::create_pool;
use maqraa::{
    build_app_state, init_tracing, pending_migrations, run_jobs_clock, run_migrations, serve, spawn_background_tasks,
    ALLOW_CLOCK_VAR,
};

#[derive(Parser)]
#[command(name = "maqraa-backend")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Create an admin user (bootstrap when no admin exists yet)
    CreateAdmin {
        #[arg(long)]
        name: String,
        #[arg(long)]
        email: String,
        #[arg(long)]
        password: String,
    },
    /// AF-031: make the account with this Google account ID a super admin.
    /// `--email`, if given, must be that account's address. Prints the user
    /// id, never the address.
    PromoteAdmin {
        #[arg(long)]
        google_sub: Option<String>,
        #[arg(long)]
        email: Option<String>,
    },
    /// AF-031: make an admin a teacher or a student again (never the last
    /// admin). Found by `--google-sub`, or by `--email` alone.
    DemoteAdmin {
        #[arg(long)]
        google_sub: Option<String>,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        to: String,
    },
    /// AF-024 (B5): run the scheduler jobs once with the clock at `--now`
    /// (RFC 3339; default: the real time) and exit. Queued e-mails are sent
    /// by the running server's worker. Fix pass 1 (finding 15): `--now` only
    /// with `AFIFA_ALLOW_CLOCK=yes` (local stack); the database must already
    /// be migrated (this command never migrates).
    RunJobs {
        #[arg(long)]
        now: Option<String>,
    },
}

async fn create_admin(name: String, email: String, password: String) -> Result<()> {
    init_tracing()?;

    let config = AppConfig::load()?;
    let pool = create_pool(&config.database_url).await?;
    run_migrations(&pool).await?;

    let email_norm = email.trim().to_lowercase();
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE lower(trim(email)) = $1")
            .bind(&email_norm)
            .fetch_optional(&pool)
            .await?;

    if existing.is_some() {
        println!("❌ User with email {email_norm} already exists");
        std::process::exit(1);
    }

    let hash = hash_password(&password)?;
    let id = Uuid::new_v4();

    // AF-019 phase 2: the new admin and its audit row commit together.
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, role) \
         VALUES ($1, $2, $3, $4, 'admin'::user_role)",
    )
    .bind(id)
    .bind(name.trim())
    .bind(&email_norm)
    .bind(&hash)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        audit::Who::Cli,
        audit::Action::AdminCreated,
        audit::Target::user(id, &email_norm),
        serde_json::json!({}),
        None,
    )
    .await?;
    tx.commit().await?;

    println!("✅ Admin user created: {id}");
    Ok(())
}

/// AF-031: `promote-admin` and `demote-admin` (`maqraa::admin_commands`).
/// Never migrates: refuses while migrations are pending, as `run-jobs` does.
/// One line on success (the user id, on stdout), one line on refusal (on
/// stderr, exit status 1), nothing else: no log subscriber is installed, so
/// the startup log lines of the other commands are not printed either.
async fn role_command(promote: bool, google_sub: Option<String>, email: Option<String>, to: String) -> Result<()> {
    let config = AppConfig::load()?;
    let pool = create_pool(&config.database_url).await?;
    let pending = pending_migrations(&pool)
        .await
        .map_err(|e| anyhow::anyhow!("cannot read the migrations of the database: {e}"))?;
    if !pending.is_empty() {
        anyhow::bail!("the database is not migrated (pending: {pending:?}); start the server once first");
    }
    let (name, outcome) = if promote {
        ("promote-admin", maqraa::admin_commands::promote_admin(&pool, google_sub.as_deref(), email.as_deref()).await)
    } else {
        ("demote-admin", maqraa::admin_commands::demote_admin(&pool, google_sub.as_deref(), email.as_deref(), &to).await)
    };
    match outcome {
        Ok(change) => {
            println!("{name}: {change}");
            Ok(())
        }
        Err(e) => {
            eprintln!("{name}: {e}");
            std::process::exit(1);
        }
    }
}

async fn run_jobs(now: Option<String>) -> Result<()> {
    init_tracing()?;
    let allow = std::env::var(ALLOW_CLOCK_VAR).ok();
    let now = run_jobs_clock(now.as_deref(), allow.as_deref(), chrono::Utc::now()).map_err(anyhow::Error::msg)?;
    let config = AppConfig::load()?;
    let pool = create_pool(&config.database_url).await?;
    let pending = pending_migrations(&pool)
        .await
        .map_err(|e| anyhow::anyhow!("cannot read the migrations of the database: {e}"))?;
    if !pending.is_empty() {
        anyhow::bail!("the database is not migrated (pending: {pending:?}); start the server once, run-jobs never migrates");
    }
    let report = maqraa::notifications::run_jobs(&pool, &config, now).await?;
    println!("run-jobs at {now} (e-mail {}): {report:?}", if config.notifications_enabled { "on" } else { "off" });
    Ok(())
}

async fn run_server() -> Result<()> {
    init_tracing()?;

    tracing::info!("بسم الله الرحمن الرحيم");
    tracing::info!("Starting Al-Maqraa server...");

    let config = AppConfig::load()?;
    tracing::info!(
        notifications_enabled = config.notifications_enabled,
        email_provider = %config.email_provider,
        app_base_url = %config.app_base_url,
        "Loaded configuration"
    );
    tracing::debug!(recordings_path = %config.recordings_path);

    let state = build_app_state(config.clone()).await?;
    spawn_background_tasks(state.clone())?;
    let app = build_router(state);
    serve(app, &config.host, config.port).await
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::CreateAdmin {
            name,
            email,
            password,
        }) => create_admin(name, email, password).await,
        Some(Commands::PromoteAdmin { google_sub, email }) => {
            role_command(true, google_sub, email, String::new()).await
        }
        Some(Commands::DemoteAdmin { google_sub, email, to }) => role_command(false, google_sub, email, to).await,
        Some(Commands::RunJobs { now }) => run_jobs(now).await,
        None => run_server().await,
    }
}
