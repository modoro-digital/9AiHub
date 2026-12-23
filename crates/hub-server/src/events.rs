//! `GET /api/events`: SSE stream of request logs (`request` + `flow`) and
//! periodic account health. `GET /view/api/events` is the same stream with
//! viewer redaction ([`crate::viewer`]).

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

fn health_event(st: &AppState, viewer: bool) -> Option<Event> {
    let mut snap = st.router.health_snapshot(Instant::now());
    if viewer {
        crate::viewer::redact_health(&mut snap);
    }
    Event::default().event("health").json_data(snap).ok()
}

pub async fn events(State(st): State<Arc<AppState>>) -> Response {
    stream_events(st, false)
}

pub(crate) fn stream_events(st: Arc<AppState>, viewer: bool) -> Response {
    let requests = BroadcastStream::new(st.events.subscribe())
        .filter_map(move |r| async move {
            match r {
                Ok(HubEvent::Request(log)) => {
                    let req = if viewer {
                        let v = crate::viewer::redact_log((*log).clone());
                        Event::default().event("request").json_data(&v).ok()
                    } else {
                        Event::default().event("request").json_data(&*log).ok()
                    };
                    let flow = Event::default()
                        .event("flow")
                        .json_data(crate::usage::flow_of(&log))
                        .ok();
                    Some(stream::iter(
                        req.into_iter().chain(flow).collect::<Vec<_>>(),
                    ))
                }
                // Guard events name hub keys and clients: owner stream only.
                Ok(HubEvent::Guard(e)) if !viewer => {
                    let ev = Event::default().event("guard").json_data(&*e).ok();
                    Some(stream::iter(ev.into_iter().collect::<Vec<_>>()))
                }
                Ok(HubEvent::Guard(_)) => None,
                // Lagged: the UI refetches on its own; just skip.
                Err(_) => None,
            }
        })
        .flatten();
    let st_h = st.clone();
    let mut interval = tokio::time::interval(HEALTH_EVERY);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let health = IntervalStream::new(interval)
        .filter_map(move |_| std::future::ready(health_event(&st_h, viewer)));
    let merged = stream::select(requests, health).map(Ok::<Event, Infallible>);
    let st_s = st.clone();
    let body: std::pin::Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> =
        Box::pin(merged.take_until(async move { st_s.wait_shutdown().await }));
    Sse::new(body)
        .keep_alive(KeepAlive::new().interval(KEEPALIVE_EVERY))
        .into_response()
}
