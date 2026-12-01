use crate::{
    minecraft,
    store::{self, Candidate},
};
use anyhow::{Context, Result};
use futures_util::{StreamExt, stream};
use shared::{
    State,
    models::{
        ByUuid, CreatableModel,
        node::Node,
        server_activity::{CreateServerActivityOptions, ServerActivity},
    },
};
use std::{collections::HashMap, net::SocketAddr, time::Duration};
use tokio::time::{Instant, Interval, MissedTickBehavior, timeout};
use uuid::Uuid;
use wings_api::{ServerPowerAction, ServerState, client::WingsClient, servers_server_power};

const POLL_INTERVAL: Duration = Duration::from_secs(15);
const MAX_SAMPLE_GAP: Duration = Duration::from_secs(45);
const WINGS_TIMEOUT: Duration = Duration::from_secs(5);
const CONCURRENCY: usize = 4;

#[derive(Clone, Copy)]
struct IdlePeriod {
    first_empty: Instant,
    last_empty: Instant,
    uptime: Duration,
}

impl IdlePeriod {
    fn continues(self, now: Instant, uptime: Duration) -> bool {
        now.duration_since(self.last_empty) <= MAX_SAMPLE_GAP
            && uptime >= self.uptime
            && uptime >= now.duration_since(self.first_empty)
    }

    fn observe(previous: Option<Self>, now: Instant, uptime: Duration) -> Self {
        let first_empty = previous
            .filter(|period| period.continues(now, uptime))
            .map_or(now, |period| period.first_empty);
        Self {
            first_empty,
            last_empty: now,
            uptime,
        }
    }
}

pub struct Worker {
    interval: Interval,
    idle: HashMap<Uuid, (Candidate, IdlePeriod)>,
}

impl Worker {
    pub fn new() -> Self {
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        Self {
            interval,
            idle: HashMap::new(),
        }
    }

    pub async fn run(&mut self, state: &State) -> Result<()> {
        self.interval.tick().await;
        let mut previous = std::mem::take(&mut self.idle);
        let candidates = store::candidates(state.database.write()).await?;
        let mut observations = stream::iter(candidates)
            .map(|candidate| {
                let prior = previous
                    .remove(&candidate.server_uuid)
                    .filter(|(old, _)| *old == candidate)
                    .map(|(_, period)| period);
                async move {
                    let result = observe_server(state, &candidate, prior).await;
                    (candidate, result)
                }
            })
            .buffer_unordered(CONCURRENCY);

        while let Some((candidate, result)) = observations.next().await {
            match result {
                Ok(Some(period)) => {
                    self.idle.insert(candidate.server_uuid, (candidate, period));
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::debug!(server = %candidate.server_uuid, %error, "Minecraft idle sample discarded")
                }
            }
        }
        Ok(())
    }
}

async fn observe_server(
    state: &State,
    candidate: &Candidate,
    previous: Option<IdlePeriod>,
) -> Result<Option<IdlePeriod>> {
    let Some(target) = candidate.target() else {
        return Ok(None);
    };
    let node = Node::by_uuid_cached(&state.database, candidate.node_uuid).await?;
    let client = node.api_client(&state.database).await?;
    let Some(uptime) = empty_server_uptime(&client, candidate.server_uuid, target).await? else {
        return Ok(None);
    };

    let now = Instant::now();
    let idle = IdlePeriod::observe(previous, now, uptime);
    let delay = Duration::from_secs(candidate.idle_minutes as u64 * 60);
    if now.duration_since(idle.first_empty) < delay {
        return Ok(Some(idle));
    }

    if let Err(error) = confirm_and_stop(state, candidate, &client, target, idle).await {
        tracing::warn!(server = %candidate.server_uuid, %error, "Minecraft idle shutdown failed");
    }
    Ok(None)
}

async fn empty_server_uptime(
    client: &WingsClient,
    server_uuid: Uuid,
    target: SocketAddr,
) -> Result<Option<Duration>> {
    let usage = timeout(
        WINGS_TIMEOUT,
        client.get_servers_server_utilization(server_uuid),
    )
    .await
    .context("Wings utilization timed out")??
    .utilization;
    if !matches!(usage.state, ServerState::Running) || usage.uptime == 0 {
        return Ok(None);
    }
    let uptime = Duration::from_millis(usage.uptime);
    Ok((minecraft::online_players(target).await? == 0).then_some(uptime))
}

async fn confirm_and_stop(
    state: &State,
    candidate: &Candidate,
    client: &WingsClient,
    target: SocketAddr,
    idle: IdlePeriod,
) -> Result<()> {
    let mut transaction = state.database.write().begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '2s'")
        .execute(&mut *transaction)
        .await?;
    if !store::lock_candidate(&mut transaction, candidate).await? {
        return Ok(());
    }
    let Some(uptime) = empty_server_uptime(client, candidate.server_uuid, target).await? else {
        return Ok(());
    };
    if !idle.continues(Instant::now(), uptime)
        || !store::candidate_is_current(&mut transaction, candidate).await?
    {
        return Ok(());
    }

    store::mark_stop_attempt(&mut transaction, candidate.server_uuid).await?;
    let request = servers_server_power::post::RequestBody {
        action: ServerPowerAction::Stop,
        wait_seconds: None,
    };
    let result = timeout(
        WINGS_TIMEOUT,
        client.post_servers_server_power(candidate.server_uuid, &request),
    )
    .await;
    if matches!(result, Ok(Ok(_))) {
        // Finish the shutdown transaction before recording activity on a separate pool connection.
        let saved = transaction.commit().await;
        log_stop(state, candidate).await;
        saved?;
    } else {
        // A timed-out request may have reached Wings. Persist the cooldown before retrying.
        transaction.commit().await?;
        result.context("Wings stop request timed out")??;
    }
    Ok(())
}

async fn log_stop(state: &State, candidate: &Candidate) {
    tracing::info!(server = %candidate.server_uuid, idle_minutes = candidate.idle_minutes, "Minecraft idle shutdown requested");
    if let Err(error) = ServerActivity::create(
        state,
        CreateServerActivityOptions {
            server_uuid: candidate.server_uuid,
            user_uuid: None,
            impersonator_uuid: None,
            api_key_uuid: None,
            schedule_uuid: None,
            event: "server:power.action".into(),
            ip: None,
            data: serde_json::json!({
                "action": "stop",
                "source": "minecraft-idle-shutdown",
                "idle_minutes": candidate.idle_minutes,
            }),
            created: None,
        },
    )
    .await
    {
        tracing::warn!(server = %candidate.server_uuid, %error, "could not record Minecraft idle shutdown activity");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_samples_keep_the_original_start_time() {
        let start = Instant::now();
        let first = IdlePeriod::observe(None, start, Duration::from_secs(120));
        let next =
            IdlePeriod::observe(Some(first), start + POLL_INTERVAL, Duration::from_secs(135));
        assert_eq!(next.first_empty, start);
        assert_eq!(next.last_empty, start + POLL_INTERVAL);
    }

    #[test]
    fn restarts_and_missing_samples_clear_the_period() {
        let start = Instant::now();
        let first = IdlePeriod::observe(None, start, Duration::from_secs(120));
        for (elapsed, uptime) in [(15, 4), (46, 166)] {
            let now = start + Duration::from_secs(elapsed);
            let next = IdlePeriod::observe(Some(first), now, Duration::from_secs(uptime));
            assert_eq!(next.first_empty, now);
        }
        let initial = IdlePeriod::observe(None, start, Duration::from_secs(4));
        let now = start + POLL_INTERVAL;
        let next = IdlePeriod::observe(Some(initial), now, Duration::from_secs(8));
        assert_eq!(next.first_empty, now);
    }
}
