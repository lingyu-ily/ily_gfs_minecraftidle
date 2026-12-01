use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgExecutor, PgPool, Postgres, Transaction};
use std::net::{IpAddr, SocketAddr};
use utoipa::ToSchema;
use uuid::Uuid;

pub const MIN_IDLE_MINUTES: i32 = 1;
pub const MAX_IDLE_MINUTES: i32 = 1440;

#[derive(Deserialize, FromRow, Serialize, ToSchema)]
pub struct Settings {
    #[schema(minimum = 1, maximum = 1440)]
    pub idle_minutes: i32,
    pub egg_uuids: Vec<Uuid>,
}

pub async fn config<'e>(executor: impl PgExecutor<'e>) -> Result<Settings, sqlx::Error> {
    sqlx::query_as("SELECT idle_minutes, egg_uuids FROM ily_gfs_minecraftidle_config")
        .fetch_one(executor)
        .await
}

pub async fn lock_config(transaction: &mut Transaction<'_, Postgres>) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT revision FROM ily_gfs_minecraftidle_config FOR SHARE")
        .fetch_one(&mut **transaction)
        .await
}

pub async fn save_config(pool: &PgPool, settings: &Settings) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let eggs = sqlx::query_scalar::<_, Uuid>(
        "SELECT uuid FROM nest_eggs WHERE uuid = ANY($1) FOR KEY SHARE",
    )
    .bind(&settings.egg_uuids)
    .fetch_all(&mut *transaction)
    .await?;
    if eggs.len() != settings.egg_uuids.len() {
        return Ok(false);
    }

    sqlx::query(
        "UPDATE ily_gfs_minecraftidle_config
         SET idle_minutes = $1, egg_uuids = $2, revision = revision + 1
         WHERE (idle_minutes, egg_uuids) IS DISTINCT FROM ($1, $2)",
    )
    .bind(settings.idle_minutes)
    .bind(&settings.egg_uuids)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(true)
}

#[derive(FromRow, Serialize, ToSchema)]
pub struct ServerSettings {
    pub eligible: bool,
    pub enabled: bool,
    pub idle_minutes: i32,
}

pub async fn server_settings<'e>(
    executor: impl PgExecutor<'e>,
    server_uuid: Uuid,
) -> Result<ServerSettings, sqlx::Error> {
    sqlx::query_as(
        "SELECT s.egg_uuid = ANY(c.egg_uuids) AS eligible,
                COALESCE(p.enabled, true) AS enabled, c.idle_minutes
         FROM servers s
         CROSS JOIN ily_gfs_minecraftidle_config c
         LEFT JOIN ily_gfs_minecraftidle_preferences p ON p.server_uuid = s.uuid
         WHERE s.uuid = $1",
    )
    .bind(server_uuid)
    .fetch_one(executor)
    .await
}

pub async fn save_server_settings(
    transaction: &mut Transaction<'_, Postgres>,
    server_uuid: Uuid,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ily_gfs_minecraftidle_preferences (server_uuid, enabled)
         VALUES ($1, $2)
         ON CONFLICT (server_uuid) DO UPDATE
         SET enabled = EXCLUDED.enabled, revision = ily_gfs_minecraftidle_preferences.revision + 1
         WHERE ily_gfs_minecraftidle_preferences.enabled IS DISTINCT FROM EXCLUDED.enabled",
    )
    .bind(server_uuid)
    .bind(enabled)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

#[derive(Clone, Debug, Eq, FromRow, PartialEq)]
pub struct Candidate {
    pub server_uuid: Uuid,
    pub node_uuid: Uuid,
    pub egg_uuid: Uuid,
    pub allocation_uuid: Uuid,
    address: String,
    port: i32,
    pub preference_revision: i64,
    pub config_revision: i64,
    pub idle_minutes: i32,
}

impl Candidate {
    pub fn target(&self) -> Option<SocketAddr> {
        let ip = self.address.parse::<IpAddr>().ok()?.to_canonical();
        let port = u16::try_from(self.port).ok()?;
        if ip.is_unspecified() || ip.is_multicast() || port == 0 {
            return None;
        }
        if let IpAddr::V4(ip) = ip
            && ip.is_broadcast()
        {
            return None;
        }
        Some(SocketAddr::new(ip, port))
    }
}

const ELIGIBLE_SERVERS_QUERY: &str =
    "SELECT s.uuid AS server_uuid, s.node_uuid, s.egg_uuid, sa.uuid AS allocation_uuid,
            host(na.ip) AS address, na.port, COALESCE(p.revision, 0) AS preference_revision,
            c.revision AS config_revision, c.idle_minutes
     FROM ily_gfs_minecraftidle_config c
     JOIN servers s ON s.egg_uuid = ANY(c.egg_uuids)
     JOIN nodes n ON n.uuid = s.node_uuid
     JOIN server_allocations sa ON sa.uuid = s.allocation_uuid AND sa.server_uuid = s.uuid
     JOIN node_allocations na ON na.uuid = sa.allocation_uuid AND na.node_uuid = s.node_uuid
     LEFT JOIN ily_gfs_minecraftidle_preferences p ON p.server_uuid = s.uuid
     WHERE COALESCE(p.enabled, true) AND NOT n.maintenance_enabled AND NOT s.suspended
       AND s.status IS NULL AND s.destination_node_uuid IS NULL
       AND ($1::uuid IS NULL OR s.uuid = $1)";

pub async fn candidates(pool: &PgPool) -> Result<Vec<Candidate>, sqlx::Error> {
    sqlx::query_as(ELIGIBLE_SERVERS_QUERY)
        .bind(None::<Uuid>)
        .fetch_all(pool)
        .await
}

pub async fn lock_candidate(
    transaction: &mut Transaction<'_, Postgres>,
    candidate: &Candidate,
) -> Result<bool, sqlx::Error> {
    if lock_config(transaction).await? != candidate.config_revision {
        return Ok(false);
    }

    // Give default-enabled servers a row to lock against an explicit opt-out or another worker.
    sqlx::query(
        "INSERT INTO ily_gfs_minecraftidle_preferences (server_uuid)
         VALUES ($1) ON CONFLICT (server_uuid) DO NOTHING",
    )
    .bind(candidate.server_uuid)
    .execute(&mut **transaction)
    .await?;

    let can_stop = sqlx::query_scalar::<_, bool>(
        "SELECT enabled AND (last_stop_attempt_at IS NULL
                             OR last_stop_attempt_at < now() - interval '2 minutes')
         FROM ily_gfs_minecraftidle_preferences WHERE server_uuid = $1 FOR UPDATE",
    )
    .bind(candidate.server_uuid)
    .fetch_one(&mut **transaction)
    .await?;
    if !can_stop {
        return Ok(false);
    }

    Ok(true)
}

pub async fn candidate_is_current(
    transaction: &mut Transaction<'_, Postgres>,
    candidate: &Candidate,
) -> Result<bool, sqlx::Error> {
    let query = format!("{ELIGIBLE_SERVERS_QUERY} FOR SHARE OF s, n, sa, na");
    let current = sqlx::query_as::<_, Candidate>(sqlx::AssertSqlSafe(query))
        .bind(candidate.server_uuid)
        .fetch_optional(&mut **transaction)
        .await?;
    Ok(current.as_ref() == Some(candidate))
}

pub async fn mark_stop_attempt(
    transaction: &mut Transaction<'_, Postgres>,
    server_uuid: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ily_gfs_minecraftidle_preferences SET last_stop_attempt_at = now()
         WHERE server_uuid = $1",
    )
    .bind(server_uuid)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}
