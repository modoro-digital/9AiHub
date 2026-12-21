//! `GET /api/events`: SSE stream of request logs and periodic account health.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::stream::{self, Stream, StreamExt};
use tokio_stream::wrappers::{BroadcastStream, IntervalStream};

use crate::state::{AppState, HubEvent};

const HEALTH_EVERY: Duration = Duration::from_secs(5);
const KEEPALIVE_EVERY: Duration = Duration::from_secs(15);

fn health_event(st: &AppState) -> Option<Event> {
    let snap = st.router.health_snapshot(Instant::now());
    Event::default().event("health").json_data(snap).ok()
}

pub async fn events(State(st): State<Arc<AppState>>) -> Response {
    let requests = BroadcastStream::new(st.events.subscribe()).filter_map(|r| async move {
        match r {
            Ok(HubEvent::Request(log)) => Event::default().event("request").json_data(&*log).ok(),
            // Lagged: the UI refetches on its own; just skip.
            Err(_) => None,
        }
    });
    let st_h = st.clone();
    let mut interval = tokio::time::interval(HEALTH_EVERY);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let health =
        IntervalStream::new(interval).filter_map(move |_| std::future::ready(health_event(&st_h)));
    let merged = stream::select(requests, health).map(Ok::<Event, Infallible>);
    let st_s = st.clone();
    let body: std::pin::Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> =
        Box::pin(merged.take_until(async move { st_s.wait_shutdown().await }));
    Sse::new(body)
        .keep_alive(KeepAlive::new().interval(KEEPALIVE_EVERY))
        .into_response()
}
