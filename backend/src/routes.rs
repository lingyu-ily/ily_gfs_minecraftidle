use crate::{PACKAGE_NAME, SETTINGS_PERMISSION, store};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use shared::{
    GetState, Payload, State,
    models::{
        admin_activity::GetAdminActivityLogger,
        server::{GetServer, GetServerActivityLogger},
        user::GetPermissionManager,
    },
    response::{ApiResponse, ApiResponseResult},
};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

#[derive(sqlx::FromRow, Serialize, ToSchema)]
struct Egg {
    uuid: Uuid,
    name: String,
    nest_name: String,
}

#[derive(Serialize, ToSchema)]
struct AdminSettings {
    settings: store::Settings,
    eggs: Vec<Egg>,
}

#[utoipa::path(get, path = "/settings", responses((status = OK, body = AdminSettings)))]
async fn get_admin(state: GetState, permissions: GetPermissionManager) -> ApiResponseResult {
    permissions.has_admin_permission("extensions.manage")?;
    let pool = state.database.write();
    let settings = store::config(pool).await?;
    let eggs = sqlx::query_as(
        "SELECT e.uuid, e.name, n.name AS nest_name FROM nest_eggs e JOIN nests n ON e.nest_uuid = n.uuid
         ORDER BY n.name, e.name, e.uuid",
    )
    .fetch_all(pool)
    .await?;
    ApiResponse::new_serialized(AdminSettings { settings, eggs }).ok()
}

#[utoipa::path(put, path = "/settings", request_body = store::Settings, responses((status = OK, body = store::Settings)))]
async fn put_admin(
    state: GetState,
    permissions: GetPermissionManager,
    activity: GetAdminActivityLogger,
    Payload(mut input): Payload<store::Settings>,
) -> ApiResponseResult {
    permissions.has_admin_permission("extensions.manage")?;
    if !(store::MIN_IDLE_MINUTES..=store::MAX_IDLE_MINUTES).contains(&input.idle_minutes) {
        return Err(
            ApiResponse::error("Idle time must be between 1 and 1440 minutes.")
                .with_status(StatusCode::BAD_REQUEST),
        );
    }
    input.egg_uuids.sort_unstable();
    input.egg_uuids.dedup();
    if !store::save_config(state.database.write(), &input).await? {
        return Err(
            ApiResponse::error("One or more selected Eggs no longer exist.")
                .with_status(StatusCode::BAD_REQUEST),
        );
    }
    activity
        .log(
            "settings:extensions.minecraft-idle.update",
            serde_json::json!({ "extension": PACKAGE_NAME, "idle_minutes": input.idle_minutes }),
        )
        .await;
    ApiResponse::new_serialized(input).ok()
}

#[derive(Deserialize, ToSchema)]
struct ServerInput {
    enabled: bool,
}

#[utoipa::path(get, path = "/settings", responses((status = OK, body = store::ServerSettings)))]
async fn get_server(state: GetState, server: GetServer) -> ApiResponseResult {
    let settings = store::server_settings(state.database.write(), server.uuid).await?;
    ApiResponse::new_serialized(settings).ok()
}

#[utoipa::path(put, path = "/settings", request_body = ServerInput, responses((status = OK, body = store::ServerSettings)))]
async fn put_server(
    state: GetState,
    server: GetServer,
    permissions: GetPermissionManager,
    activity: GetServerActivityLogger,
    Payload(input): Payload<ServerInput>,
) -> ApiResponseResult {
    permissions.has_server_permission(SETTINGS_PERMISSION)?;
    permissions.has_server_permission("control.stop")?;

    let mut transaction = state.database.write().begin().await?;
    store::lock_config(&mut transaction).await?;
    let previous = store::server_settings(&mut *transaction, server.uuid).await?;
    if !previous.eligible {
        return Err(
            ApiResponse::error("This server is not eligible for idle shutdown.")
                .with_status(StatusCode::CONFLICT),
        );
    }
    store::save_server_settings(&mut transaction, server.uuid, input.enabled).await?;
    transaction.commit().await?;

    activity
        .log(
            "server:settings.minecraft-idle",
            serde_json::json!({ "enabled": input.enabled }),
        )
        .await;
    ApiResponse::new_serialized(store::ServerSettings {
        enabled: input.enabled,
        ..previous
    })
    .ok()
}

pub fn admin(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(get_admin, put_admin))
        .with_state(state.clone())
}

pub fn server(state: &State) -> OpenApiRouter<State> {
    OpenApiRouter::new()
        .routes(routes!(get_server, put_server))
        .with_state(state.clone())
}
