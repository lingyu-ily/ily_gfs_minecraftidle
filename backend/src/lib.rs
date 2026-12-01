use shared::{
    State,
    extensions::{
        Extension, ExtensionPermissionsBuilder, ExtensionRouteBuilder,
        background_tasks::BackgroundTaskBuilder,
    },
};
use std::sync::Arc;
use tokio::sync::Mutex;

mod minecraft;
mod routes;
mod store;
mod worker;

const PACKAGE_NAME: &str = "ily.gfs.minecraftidle";
const SETTINGS_PERMISSION: &str = "settings.minecraft-idle";
const EXTENSION_ROUTE: &str = "/extensions/ily.gfs.minecraftidle";

#[derive(Default)]
pub struct ExtensionStruct;

#[async_trait::async_trait]
impl Extension for ExtensionStruct {
    async fn initialize_permissions(
        &mut self,
        _state: State,
        builder: ExtensionPermissionsBuilder,
    ) -> ExtensionPermissionsBuilder {
        builder.mutate_server_permission_group("settings", |group| {
            group.permissions.insert(
                "minecraft-idle",
                "Change whether this Minecraft server shuts down when empty.",
            );
        })
    }

    async fn initialize_router(
        &mut self,
        state: State,
        builder: ExtensionRouteBuilder,
    ) -> ExtensionRouteBuilder {
        builder
            .add_admin_api_router(|router| router.nest(EXTENSION_ROUTE, routes::admin(&state)))
            .add_client_server_api_router(|router| {
                router.nest(EXTENSION_ROUTE, routes::server(&state))
            })
    }

    async fn initialize_background_tasks(
        &mut self,
        _state: State,
        builder: BackgroundTaskBuilder,
    ) -> BackgroundTaskBuilder {
        let worker = Arc::new(Mutex::new(worker::Worker::new()));
        builder
            .add_task(PACKAGE_NAME, move |state| {
                let worker = Arc::clone(&worker);
                async move { worker.lock().await.run(&state).await }
            })
            .await;
        builder
    }
}
