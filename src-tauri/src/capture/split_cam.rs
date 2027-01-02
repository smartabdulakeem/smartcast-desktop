//! Loopback-only (`127.0.0.1`) binary RGBA camera feed server for React / Podcast Split-Screen mode.
//!
//! - `/split-cam-ingest?token=<token>`: receives binary frames `[width_u32_le][height_u32_le][rgba]`
//!   from `viewer-stage` (`camera-stage.ts`), supporting all 3 camera sources (System Webcam,
//!   Browser WebRTC Phone, SmartCast Android Native) + AI Cutout/Blur + Mirror + Name Badge.
//! - `/split-cam-preview?token=<token>`: fans out frames to invisible `presenter-hud` so the presenter
//!   sees a live self-view mini-preview without covering the desktop video or opening a second camera.

use crate::phone_cam::qr::generate_session_token;
use crate::phone_cam::server::validate_token;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr, TcpListener as StdTcpListener};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};

pub const EVENT_SPLIT_CAM_FEED: &str = "smartcast://split-cam-feed";

const MAX_CAM_DIM: u32 = 1280;
const FRAME_STALE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitCamFeedInfo {
    pub ingest_ws_url: String,
    pub preview_ws_url: String,
}

#[derive(Debug, Clone)]
pub struct SplitCameraFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub updated_at: Instant,
}

#[derive(Debug, Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

struct FeedServerState {
    token: String,
    latest_frame: Arc<Mutex<Option<SplitCameraFrame>>>,
    preview_tx: broadcast::Sender<Arc<Vec<u8>>>,
}

/// Parses a binary `[width_u32_le][height_u32_le][rgba]` packet into `(width, height, rgba_slice)`.
pub fn parse_binary_rgba_frame(bytes: &[u8]) -> Option<(u32, u32, &[u8])> {
    if bytes.len() < 8 {
        return None;
    }
    let width = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let height = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if width == 0 || height == 0 || width > MAX_CAM_DIM || height > MAX_CAM_DIM {
        return None;
    }
    let expected_pixels = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    let pixel_slice = &bytes[8..];
    if pixel_slice.len() != expected_pixels {
        return None;
    }
    Some((width, height, pixel_slice))
}

async fn ingest_ws_handler(
    State(state): State<Arc<FeedServerState>>,
    query: Result<Query<TokenQuery>, axum::extract::rejection::QueryRejection>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    let provided = query.ok().and_then(|q| q.0.token);
    if !validate_token(&state.token, provided.as_deref()) {
        return (StatusCode::UNAUTHORIZED, "Invalid split-cam token").into_response();
    }
    match ws {
        Ok(upgrade) => upgrade.on_upgrade(move |socket| handle_ingest_socket(socket, state)),
        Err(_) => (StatusCode::UPGRADE_REQUIRED, "WebSocket upgrade required").into_response(),
    }
}

async fn handle_ingest_socket(socket: WebSocket, state: Arc<FeedServerState>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut last_preview_push = Instant::now() - Duration::from_secs(1);

    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Binary(bytes) => {
                if let Some((w, h, pixels)) = parse_binary_rgba_frame(&bytes) {
                    if let Ok(mut guard) = state.latest_frame.lock() {
                        *guard = Some(SplitCameraFrame {
                            width: w,
                            height: h,
                            rgba: pixels.to_vec(),
                            updated_at: Instant::now(),
                        });
                    }
                    // Throttle preview fan-out to ~15 fps so HUD mini-preview stays feather-light
                    if state.preview_tx.receiver_count() > 0
                        && last_preview_push.elapsed() >= Duration::from_millis(66)
                    {
                        last_preview_push = Instant::now();
                        let _ = state.preview_tx.send(Arc::new(bytes.to_vec()));
                    }
                }
            }
            Message::Text(text) if text.as_str() == "clear" => {
                if let Ok(mut guard) = state.latest_frame.lock() {
                    *guard = None;
                }
            }
            Message::Ping(p) => {
                if ws_tx.send(Message::Pong(p)).await.is_err() {
                    break;
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
}

async fn preview_ws_handler(
    State(state): State<Arc<FeedServerState>>,
    query: Result<Query<TokenQuery>, axum::extract::rejection::QueryRejection>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    let provided = query.ok().and_then(|q| q.0.token);
    if !validate_token(&state.token, provided.as_deref()) {
        return (StatusCode::UNAUTHORIZED, "Invalid split-cam preview token").into_response();
    }
    match ws {
        Ok(upgrade) => upgrade.on_upgrade(move |socket| handle_preview_socket(socket, state)),
        Err(_) => (StatusCode::UPGRADE_REQUIRED, "WebSocket upgrade required").into_response(),
    }
}

async fn handle_preview_socket(socket: WebSocket, state: Arc<FeedServerState>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut rx = state.preview_tx.subscribe();

    loop {
        tokio::select! {
            frame = rx.recv() => {
                match frame {
                    Ok(bytes) => {
                        if ws_tx.send(Message::Binary((*bytes).clone().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Ping(p))) => {
                        if ws_tx.send(Message::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }
}

struct RunningFeedServer {
    info: SplitCamFeedInfo,
    shutdown_tx: watch::Sender<bool>,
    thread: Option<JoinHandle<()>>,
}

/// Manages the on-demand loopback WebSocket camera feed used during React / Podcast split mode.
pub struct SplitCameraFeedManager {
    latest_frame: Arc<Mutex<Option<SplitCameraFrame>>>,
    running: Mutex<Option<RunningFeedServer>>,
}

impl Default for SplitCameraFeedManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SplitCameraFeedManager {
    pub fn new() -> Self {
        Self {
            latest_frame: Arc::new(Mutex::new(None)),
            running: Mutex::new(None),
        }
    }

    pub fn latest_frame_handle(&self) -> Arc<Mutex<Option<SplitCameraFrame>>> {
        Arc::clone(&self.latest_frame)
    }

    /// Reads a fresh (non-stale) camera frame into `out_rgba`, returning `Some((w, h))`.
    pub fn read_fresh_frame(
        handle: &Arc<Mutex<Option<SplitCameraFrame>>>,
        out_rgba: &mut Vec<u8>,
    ) -> Option<(u32, u32)> {
        let guard = handle.lock().ok()?;
        let frame = guard.as_ref()?;
        if frame.updated_at.elapsed() > FRAME_STALE_TIMEOUT {
            return None;
        }
        if out_rgba.len() != frame.rgba.len() {
            out_rgba.resize(frame.rgba.len(), 0);
        }
        out_rgba.copy_from_slice(&frame.rgba);
        Some((frame.width, frame.height))
    }

    pub fn clear_frame(&self) {
        if let Ok(mut guard) = self.latest_frame.lock() {
            *guard = None;
        }
    }

    /// Starts the loopback split-camera feed server if not already running and returns its URLs.
    pub fn ensure_started(&self) -> Result<SplitCamFeedInfo, String> {
        let mut guard = self
            .running
            .lock()
            .map_err(|_| "SplitCameraFeedManager lock poisoned".to_string())?;
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.info.clone());
        }

        let std_listener = StdTcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|e| format!("Failed to bind loopback split-cam port: {e}"))?;
        let port = std_listener
            .local_addr()
            .map_err(|e| format!("Failed to read bound split-cam port: {e}"))?
            .port();
        std_listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to set nonblocking split-cam listener: {e}"))?;

        let token = generate_session_token();
        let info = SplitCamFeedInfo {
            ingest_ws_url: format!("ws://127.0.0.1:{port}/split-cam-ingest?token={token}"),
            preview_ws_url: format!("ws://127.0.0.1:{port}/split-cam-preview?token={token}"),
        };

        let (preview_tx, _) = broadcast::channel::<Arc<Vec<u8>>>(2);
        let state = Arc::new(FeedServerState {
            token,
            latest_frame: Arc::clone(&self.latest_frame),
            preview_tx,
        });

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let thread = thread::Builder::new()
            .name("smartcast-split-cam".to_string())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let Ok(listener) = TcpListener::from_std(std_listener) else {
                        return;
                    };
                    let app = Router::new()
                        .route("/split-cam-ingest", get(ingest_ws_handler))
                        .route("/split-cam-preview", get(preview_ws_handler))
                        .with_state(state);

                    let _ = axum::serve(listener, app)
                        .with_graceful_shutdown(async move {
                            while shutdown_rx.changed().await.is_ok() {
                                if *shutdown_rx.borrow() {
                                    break;
                                }
                            }
                        })
                        .await;
                });
            })
            .map_err(|e| format!("Failed to spawn split-cam server thread: {e}"))?;

        *guard = Some(RunningFeedServer {
            info: info.clone(),
            shutdown_tx,
            thread: Some(thread),
        });
        Ok(info)
    }

    pub fn current_info(&self) -> Option<SplitCamFeedInfo> {
        self.running
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|r| r.info.clone()))
    }

    pub fn stop(&self) {
        let existing = self.running.lock().ok().and_then(|mut g| g.take());
        if let Some(mut srv) = existing {
            let _ = srv.shutdown_tx.send(true);
            if let Some(handle) = srv.thread.take() {
                let _ = handle.join();
            }
        }
        self.clear_frame();
    }
}

impl Drop for SplitCameraFeedManager {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_binary_rgba_frame_validation() {
        // Valid 2x2 RGBA frame (8 header + 16 pixels = 24 bytes)
        let mut buf = Vec::new();
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&[255u8; 16]);
        let parsed = parse_binary_rgba_frame(&buf).expect("valid 2x2 frame");
        assert_eq!(parsed.0, 2);
        assert_eq!(parsed.1, 2);
        assert_eq!(parsed.2.len(), 16);

        // Reject truncated, oversized, or zero-dim packets
        assert!(parse_binary_rgba_frame(&buf[..10]).is_none());
        assert!(parse_binary_rgba_frame(&[0, 0, 0, 0, 2, 0, 0, 0]).is_none());
        let mut huge = Vec::new();
        huge.extend_from_slice(&2000u32.to_le_bytes());
        huge.extend_from_slice(&2000u32.to_le_bytes());
        assert!(parse_binary_rgba_frame(&huge).is_none());
    }

    #[test]
    fn test_split_cam_feed_server_lifecycle() {
        let mgr = SplitCameraFeedManager::new();
        assert!(mgr.current_info().is_none());

        let info = mgr.ensure_started().expect("start loopback split-cam feed");
        assert!(info.ingest_ws_url.starts_with("ws://127.0.0.1:"));
        assert!(info.preview_ws_url.starts_with("ws://127.0.0.1:"));
        assert_eq!(mgr.ensure_started().expect("idempotent"), info);

        mgr.stop();
        assert!(mgr.current_info().is_none());
    }
}
