use crate::phone_cam::qr::{
    detect_lan_ipv4, generate_session_token, render_qr_svg, PhoneBridgeMode, PhoneSessionInfo,
};
use crate::phone_cam::usb_bridge::{
    find_adb_binary, launch_smartcast_android_pc_cam, list_adb_devices, remove_usb_reverse,
    setup_usb_reverse, AdbDeviceState,
};
use crate::security::constant_time_eq;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::{Datelike, Duration, Utc};
use futures_util::{SinkExt, StreamExt};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair, SanType,
    PKCS_ECDSA_P256_SHA256,
};
use rustls::ServerConfig;
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, TcpListener as StdTcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tauri::{AppHandle, Emitter};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt;

pub const EVENT_WEBRTC_SIGNAL: &str = "smartcast://webrtc-signal";
pub const EVENT_PHONE_CAM_STATUS: &str = "smartcast://phone-cam-status";

const MOBILE_PAGE_HTML: &str = include_str!("mobile_page.html");
const CERT_FILE_NAME: &str = "phone-cam-cert.pem";
const KEY_FILE_NAME: &str = "phone-cam-key.pem";
const META_FILE_NAME: &str = "phone-cam-meta.txt";
const CERT_META_VERSION: &str = "v1";

const MAX_NATIVE_JPEG_BYTES: usize = 655_360;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCamStatusPayload {
    pub connected: bool,
    pub mode: Option<PhoneBridgeMode>,
    pub device_label: Option<String>,
    pub native_stream: bool,
    pub viewer_ws_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

struct ActivePhoneSocket {
    id: u64,
    outbound_tx: mpsc::UnboundedSender<String>,
    disconnect_tx: Option<oneshot::Sender<String>>,
}

/// Shared runtime state for the embedded Phone Camera Bridge HTTP/HTTPS + WebSocket router.
pub struct PhoneCamServerState {
    active_token: RwLock<String>,
    viewer_token: String,
    viewer_ws_url: RwLock<Option<String>>,
    stopped: AtomicBool,
    mode: PhoneBridgeMode,
    app_handle: Option<AppHandle>,
    phone_connected: AtomicBool,
    native_stream: AtomicBool,
    device_label: Mutex<Option<String>>,
    active_phone: Mutex<Option<ActivePhoneSocket>>,
    native_frame_tx: broadcast::Sender<Arc<Vec<u8>>>,
    next_conn_id: AtomicU64,
}

impl PhoneCamServerState {
    pub fn new(token: String, mode: PhoneBridgeMode, app_handle: Option<AppHandle>) -> Self {
        let (native_frame_tx, _) = broadcast::channel(2);
        Self {
            active_token: RwLock::new(token),
            viewer_token: generate_session_token(),
            viewer_ws_url: RwLock::new(None),
            stopped: AtomicBool::new(false),
            mode,
            app_handle,
            phone_connected: AtomicBool::new(false),
            native_stream: AtomicBool::new(false),
            device_label: Mutex::new(None),
            active_phone: Mutex::new(None),
            native_frame_tx,
            next_conn_id: AtomicU64::new(1),
        }
    }

    pub fn viewer_token(&self) -> &str {
        &self.viewer_token
    }

    pub fn set_viewer_ws_url(&self, url: String) {
        if let Ok(mut guard) = self.viewer_ws_url.write() {
            *guard = Some(url);
        }
    }

    pub fn viewer_ws_url(&self) -> Option<String> {
        self.viewer_ws_url.read().ok().and_then(|g| g.clone())
    }

    pub fn is_native_stream(&self) -> bool {
        self.native_stream.load(Ordering::Acquire)
    }

    pub fn subscribe_native_frames(&self) -> broadcast::Receiver<Arc<Vec<u8>>> {
        self.native_frame_tx.subscribe()
    }

    pub fn publish_native_frame(&self, bytes: Vec<u8>) {
        if bytes.len() >= 16 && bytes.len() <= MAX_NATIVE_JPEG_BYTES {
            let _ = self.native_frame_tx.send(Arc::new(bytes));
        }
    }

    pub fn current_token(&self) -> String {
        self.active_token
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Replaces the active pairing token and immediately disconnects any phone using the old token.
    pub fn set_token(&self, new_token: String) {
        if let Ok(mut guard) = self.active_token.write() {
            *guard = new_token;
        }
        self.disconnect_active_phone("Session token rotated");
    }

    /// Permanently invalidates the active session token and immediately disconnects any active phone.
    /// Prevents pooled HTTP/1.1 keep-alive sockets from reloading `/cam` or upgrading `/ws` after `stop()`.
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Ok(mut guard) = self.active_token.write() {
            guard.clear();
        }
        self.disconnect_active_phone("Bridge stopped");
    }

    pub fn is_phone_connected(&self) -> bool {
        self.phone_connected.load(Ordering::Acquire)
    }

    pub fn disconnect_active_phone(&self, reason: &str) {
        let existing = self
            .active_phone
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(mut sock) = existing {
            if let Some(tx) = sock.disconnect_tx.take() {
                let _ = tx.send(reason.to_string());
            }
        }
        let was_connected = self.phone_connected.swap(false, Ordering::AcqRel);
        self.native_stream.store(false, Ordering::Release);
        if let Ok(mut label) = self.device_label.lock() {
            *label = None;
        }
        if was_connected {
            self.emit_status(false, Some(self.mode), None);
        }
    }

    pub fn send_signal(&self, payload: serde_json::Value) -> Result<(), String> {
        let serialized = serde_json::to_string(&payload)
            .map_err(|e| format!("Failed to serialize WebRTC signal payload: {e}"))?;
        let tx = {
            let guard = self
                .active_phone
                .lock()
                .map_err(|_| "Phone socket state lock poisoned".to_string())?;
            guard.as_ref().map(|s| s.outbound_tx.clone())
        };
        let Some(sender) = tx else {
            return Err("No phone camera is currently connected.".to_string());
        };
        sender
            .send(serialized)
            .map_err(|_| "Phone camera connection was closed.".to_string())
    }

    fn register_socket(
        &self,
        outbound_tx: mpsc::UnboundedSender<String>,
        disconnect_tx: oneshot::Sender<String>,
    ) -> Option<u64> {
        self.register_socket_with_kind(outbound_tx, disconnect_tx, false)
    }

    fn register_socket_with_kind(
        &self,
        outbound_tx: mpsc::UnboundedSender<String>,
        disconnect_tx: oneshot::Sender<String>,
        is_native: bool,
    ) -> Option<u64> {
        let mut guard = self.active_phone.lock().ok()?;
        if self.stopped.load(Ordering::Acquire) || self.current_token().is_empty() {
            return None;
        }
        let id = self.next_conn_id.fetch_add(1, Ordering::AcqRel);
        let replaced = guard.replace(ActivePhoneSocket {
            id,
            outbound_tx,
            disconnect_tx: Some(disconnect_tx),
        });
        drop(guard);

        if let Some(mut old) = replaced {
            if let Some(tx) = old.disconnect_tx.take() {
                let _ = tx.send("Replaced by newer phone camera connection".to_string());
            }
        }
        if let Ok(mut label) = self.device_label.lock() {
            *label = if is_native {
                Some("SmartCast Android".to_string())
            } else {
                None
            };
        }
        self.native_stream.store(is_native, Ordering::Release);
        self.phone_connected.store(true, Ordering::Release);
        self.emit_status(
            true,
            Some(self.mode),
            if is_native {
                Some("SmartCast Android".to_string())
            } else {
                None
            },
        );
        Some(id)
    }

    fn unregister_socket_if_current(&self, conn_id: u64) {
        let removed_current = if let Ok(mut guard) = self.active_phone.lock() {
            if guard.as_ref().map(|s| s.id) == Some(conn_id) {
                *guard = None;
                true
            } else {
                false
            }
        } else {
            false
        };

        if removed_current {
            self.phone_connected.store(false, Ordering::Release);
            self.native_stream.store(false, Ordering::Release);
            if let Ok(mut label) = self.device_label.lock() {
                *label = None;
            }
            self.emit_status(false, Some(self.mode), None);
        }
    }

    fn update_device_label(&self, new_label: String) {
        if let Ok(mut guard) = self.device_label.lock() {
            *guard = Some(new_label.clone());
        }
        if self.is_phone_connected() {
            self.emit_status(true, Some(self.mode), Some(new_label));
        }
    }

    fn emit_signal(&self, payload: serde_json::Value) {
        if let Some(app) = &self.app_handle {
            let _ = app.emit(EVENT_WEBRTC_SIGNAL, payload);
        }
    }

    fn emit_status(
        &self,
        connected: bool,
        mode: Option<PhoneBridgeMode>,
        device_label: Option<String>,
    ) {
        if let Some(app) = &self.app_handle {
            let native_stream = connected && self.is_native_stream();
            let viewer_ws_url = if native_stream {
                self.viewer_ws_url()
            } else {
                None
            };
            let _ = app.emit(
                EVENT_PHONE_CAM_STATUS,
                PhoneCamStatusPayload {
                    connected,
                    mode,
                    device_label,
                    native_stream,
                    viewer_ws_url,
                },
            );
        }
    }
}

/// Validates a session token using constant-time byte equality.
/// Always returns `false` when `expected` is empty or `provided` is missing/empty.
pub fn validate_token(expected: &str, provided: Option<&str>) -> bool {
    if expected.is_empty() {
        return false;
    }
    match provided {
        Some(candidate) if !candidate.is_empty() => {
            constant_time_eq(expected.as_bytes(), candidate.as_bytes())
        }
        _ => false,
    }
}

fn cert_meta_signature(lan_ip: Option<Ipv4Addr>) -> String {
    match lan_ip {
        Some(ip) => format!("{CERT_META_VERSION}:{ip}"),
        None => format!("{CERT_META_VERSION}:none"),
    }
}

fn parse_tls_identity(
    cert_pem: &[u8],
    key_pem: &[u8],
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), String> {
    let cert = CertificateDer::from_pem_slice(cert_pem)
        .map_err(|e| format!("Failed to parse TLS certificate PEM: {e}"))?;
    let key = PrivateKeyDer::from_pem_slice(key_pem)
        .map_err(|e| format!("Failed to parse TLS private key PEM: {e}"))?;
    Ok((vec![cert], key))
}

fn build_tls_acceptor(cert_pem: &[u8], key_pem: &[u8]) -> Result<TlsAcceptor, String> {
    let (certs, key) = parse_tls_identity(cert_pem, key_pem)?;
    // Explicitly use the pure-Rust/ring crypto provider so `x86_64-pc-windows-gnu` compiles with
    // zero MSVC/NASM (`aws-lc-rs`) or OpenSSL dependencies.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut server_config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("Failed to configure TLS protocol versions: {e}"))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("Failed to initialize rustls server certificate: {e}"))?;
    // Force HTTP/1.1 ALPN so mobile browsers always use standard HTTP/1.1 WebSocket upgrade over TLS.
    server_config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(server_config)))
}

/// Loads a cached self-signed local TLS certificate + private key PEM from `cert_dir`,
/// or generates a fresh ECDSA P-256 certificate containing SAN entries for `localhost`,
/// `127.0.0.1`, and `lan_ip`. Automatically regenerates if `lan_ip` changes or cache is corrupted.
pub fn load_or_generate_local_tls_cert(
    cert_dir: &Path,
    lan_ip: Option<Ipv4Addr>,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    std::fs::create_dir_all(cert_dir).map_err(|e| {
        format!(
            "Failed to create certificate directory {}: {e}",
            cert_dir.display()
        )
    })?;

    let cert_path = cert_dir.join(CERT_FILE_NAME);
    let key_path = cert_dir.join(KEY_FILE_NAME);
    let meta_path = cert_dir.join(META_FILE_NAME);
    let expected_meta = cert_meta_signature(lan_ip);

    if let (Ok(meta), Ok(cert_bytes), Ok(key_bytes)) = (
        std::fs::read_to_string(&meta_path),
        std::fs::read(&cert_path),
        std::fs::read(&key_path),
    ) {
        if meta.trim() == expected_meta
            && !cert_bytes.is_empty()
            && !key_bytes.is_empty()
            && parse_tls_identity(&cert_bytes, &key_bytes).is_ok()
        {
            return Ok((cert_bytes, key_bytes));
        }
    }

    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, "SmartCast Local Camera Bridge");
    dn.push(DnType::OrganizationName, "SmartCast Desktop");
    params.distinguished_name = dn;
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];

    let now = Utc::now();
    let not_before = now - Duration::days(1);
    let not_after = now + Duration::days(365);
    params.not_before = rcgen::date_time_ymd(
        not_before.year(),
        not_before.month() as u8,
        not_before.day() as u8,
    );
    params.not_after = rcgen::date_time_ymd(
        not_after.year(),
        not_after.month() as u8,
        not_after.day() as u8,
    );

    let mut sans = vec![
        SanType::DnsName(
            "localhost"
                .try_into()
                .map_err(|e| format!("Invalid localhost SAN: {e}"))?,
        ),
        SanType::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST)),
    ];
    if let Some(ip) = lan_ip {
        if ip != Ipv4Addr::LOCALHOST {
            sans.push(SanType::IpAddress(IpAddr::V4(ip)));
        }
    }
    params.subject_alt_names = sans;

    let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
        .map_err(|e| format!("Failed to generate ECDSA P-256 TLS keypair: {e}"))?;
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| format!("Failed to self-sign local SmartCast TLS certificate: {e}"))?;

    let cert_pem = cert.pem().into_bytes();
    let key_pem = key_pair.serialize_pem().into_bytes();

    std::fs::write(&cert_path, &cert_pem)
        .map_err(|e| format!("Failed to save TLS cert {}: {e}", cert_path.display()))?;
    std::fs::write(&key_path, &key_pem)
        .map_err(|e| format!("Failed to save TLS key {}: {e}", key_path.display()))?;
    std::fs::write(&meta_path, expected_meta.as_bytes())
        .map_err(|e| format!("Failed to save TLS metadata {}: {e}", meta_path.display()))?;

    Ok((cert_pem, key_pem))
}

fn unauthorized_response() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::CACHE_CONTROL, "no-store")],
        "Unauthorized: invalid, missing, or rotated SmartCast session token",
    )
        .into_response()
}

async fn cam_page_handler(
    State(state): State<Arc<PhoneCamServerState>>,
    query: Result<Query<TokenQuery>, axum::extract::rejection::QueryRejection>,
) -> Response {
    if state.is_stopped() {
        return unauthorized_response();
    }
    let provided = query.ok().and_then(|q| q.0.token);
    let expected = state.current_token();
    if !validate_token(&expected, provided.as_deref()) {
        return unauthorized_response();
    }

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store, no-cache, must-revalidate"),
        ],
        MOBILE_PAGE_HTML,
    )
        .into_response()
}

async fn ws_signal_handler(
    State(state): State<Arc<PhoneCamServerState>>,
    query: Result<Query<TokenQuery>, axum::extract::rejection::QueryRejection>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    if state.is_stopped() {
        return unauthorized_response();
    }
    let provided = query.ok().and_then(|q| q.0.token);
    let expected = state.current_token();
    if !validate_token(&expected, provided.as_deref()) {
        return unauthorized_response();
    }

    match ws {
        Ok(upgrade) => upgrade.on_upgrade(move |socket| handle_phone_socket(socket, state)),
        Err(_) => (
            StatusCode::UPGRADE_REQUIRED,
            "WebSocket upgrade required for /ws",
        )
            .into_response(),
    }
}

async fn handle_phone_socket(socket: WebSocket, state: Arc<PhoneCamServerState>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<String>();
    let (disconnect_tx, mut disconnect_rx) = oneshot::channel::<String>();

    let Some(conn_id) = state.register_socket(outbound_tx, disconnect_tx) else {
        let _ = ws_tx
            .send(Message::Close(Some(CloseFrame {
                code: 4001,
                reason: "Bridge stopped".into(),
            })))
            .await;
        return;
    };

    loop {
        tokio::select! {
            reason = &mut disconnect_rx => {
                let close_reason = reason.unwrap_or_else(|_| "Session closed".to_string());
                let _ = ws_tx
                    .send(Message::Close(Some(CloseFrame {
                        code: 4001,
                        reason: close_reason.into(),
                    })))
                    .await;
                break;
            }
            outbound = outbound_rx.recv() => {
                match outbound {
                    Some(text) => {
                        if ws_tx.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(text.as_str()) {
                            if value.get("type").and_then(|v| v.as_str()) == Some("meta") {
                                if let Some(label) = value.get("deviceLabel").and_then(|v| v.as_str()) {
                                    let trimmed = label.trim();
                                    if !trimmed.is_empty() {
                                        state.update_device_label(trimmed.to_string());
                                    }
                                }
                            }
                            state.emit_signal(value);
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if ws_tx.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                        break;
                    }
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    state.unregister_socket_if_current(conn_id);
}

async fn ws_native_handler(
    State(state): State<Arc<PhoneCamServerState>>,
    query: Result<Query<TokenQuery>, axum::extract::rejection::QueryRejection>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    if state.is_stopped() {
        return unauthorized_response();
    }
    let provided = query.ok().and_then(|q| q.0.token);
    let expected = state.current_token();
    if !validate_token(&expected, provided.as_deref()) {
        return unauthorized_response();
    }

    match ws {
        Ok(upgrade) => upgrade.on_upgrade(move |socket| handle_native_phone_socket(socket, state)),
        Err(_) => (
            StatusCode::UPGRADE_REQUIRED,
            "WebSocket upgrade required for /ws-native",
        )
            .into_response(),
    }
}

async fn handle_native_phone_socket(socket: WebSocket, state: Arc<PhoneCamServerState>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<String>();
    let (disconnect_tx, mut disconnect_rx) = oneshot::channel::<String>();

    let Some(conn_id) = state.register_socket_with_kind(outbound_tx, disconnect_tx, true) else {
        let _ = ws_tx
            .send(Message::Close(Some(CloseFrame {
                code: 4001,
                reason: "Bridge stopped".into(),
            })))
            .await;
        return;
    };

    loop {
        tokio::select! {
            reason = &mut disconnect_rx => {
                let close_reason = reason.unwrap_or_else(|_| "Session closed".to_string());
                let _ = ws_tx
                    .send(Message::Close(Some(CloseFrame {
                        code: 4001,
                        reason: close_reason.into(),
                    })))
                    .await;
                break;
            }
            outbound = outbound_rx.recv() => {
                match outbound {
                    Some(text) => {
                        if ws_tx.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        state.publish_native_frame(bytes.to_vec());
                    }
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(text.as_str()) {
                            if value.get("type").and_then(|v| v.as_str()) == Some("meta") {
                                if let Some(label) = value.get("deviceLabel").and_then(|v| v.as_str()) {
                                    let trimmed = label.trim();
                                    if !trimmed.is_empty() {
                                        state.update_device_label(trimmed.to_string());
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if ws_tx.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                        break;
                    }
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    state.unregister_socket_if_current(conn_id);
}

async fn ws_viewer_frames_handler(
    State(state): State<Arc<PhoneCamServerState>>,
    query: Result<Query<TokenQuery>, axum::extract::rejection::QueryRejection>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    if state.is_stopped() {
        return unauthorized_response();
    }
    let provided = query.ok().and_then(|q| q.0.token);
    if !validate_token(state.viewer_token(), provided.as_deref()) {
        return unauthorized_response();
    }

    match ws {
        Ok(upgrade) => upgrade.on_upgrade(move |socket| handle_viewer_frame_socket(socket, state)),
        Err(_) => (
            StatusCode::UPGRADE_REQUIRED,
            "WebSocket upgrade required for /viewer-frames",
        )
            .into_response(),
    }
}

async fn handle_viewer_frame_socket(socket: WebSocket, state: Arc<PhoneCamServerState>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut frame_rx = state.subscribe_native_frames();

    loop {
        tokio::select! {
            frame = frame_rx.recv() => {
                match frame {
                    Ok(jpeg) => {
                        if ws_tx.send(Message::Binary((*jpeg).clone().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        // Drop stale frames cleanly so live camera latency stays < 40 ms.
                        continue;
                    }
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

/// Builds the pure Axum router for `/cam`, `/ws` (browser WebRTC), and `/ws-native` (SmartCast Android).
pub fn build_phone_cam_router(state: Arc<PhoneCamServerState>) -> Router {
    Router::new()
        .route("/cam", get(cam_page_handler))
        .route("/ws", get(ws_signal_handler))
        .route("/ws-native", get(ws_native_handler))
        .with_state(state)
}

/// Builds the loopback-only Axum router delivering binary JPEG frames to Desktop's `viewer-stage`.
pub fn build_local_viewer_router(state: Arc<PhoneCamServerState>) -> Router {
    Router::new()
        .route("/viewer-frames", get(ws_viewer_frames_handler))
        .with_state(state)
}

async fn wait_for_shutdown(rx: &mut watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
}

async fn run_https_server(
    std_listener: StdTcpListener,
    tls_acceptor: TlsAcceptor,
    router: Router,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let Ok(listener) = TcpListener::from_std(std_listener) else {
        return;
    };

    loop {
        tokio::select! {
            _ = wait_for_shutdown(&mut shutdown_rx) => {
                break;
            }
            accepted = listener.accept() => {
                let Ok((tcp_stream, _peer)) = accepted else {
                    continue;
                };
                let acceptor = tls_acceptor.clone();
                let app = router.clone();
                let mut conn_shutdown = shutdown_rx.clone();
                tokio::spawn(async move {
                    let handshake = tokio::select! {
                        _ = wait_for_shutdown(&mut conn_shutdown) => return,
                        res = tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            acceptor.accept(tcp_stream),
                        ) => res,
                    };
                    if let Ok(Ok(tls_stream)) = handshake {
                        let io = TokioIo::new(tls_stream);
                        let svc = service_fn(move |req| {
                            let app = app.clone();
                            async move { app.oneshot(req).await }
                        });
                        let conn = http1::Builder::new()
                            .serve_connection(io, svc)
                            .with_upgrades();
                        tokio::pin!(conn);
                        tokio::select! {
                            _ = &mut conn => {}
                            _ = wait_for_shutdown(&mut conn_shutdown) => {
                                conn.as_mut().graceful_shutdown();
                                let _ = tokio::time::timeout(
                                    std::time::Duration::from_secs(2),
                                    &mut conn,
                                ).await;
                            }
                        }
                    }
                });
            }
        }
    }
}

async fn run_http_server(
    std_listener: StdTcpListener,
    router: Router,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let Ok(listener) = TcpListener::from_std(std_listener) else {
        return;
    };
    let _ = axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            wait_for_shutdown(&mut shutdown_rx).await;
        })
        .await;
}

struct UsbCleanup {
    adb_path: PathBuf,
    serial: String,
    port: u16,
}

struct ActiveBridge {
    session: PhoneSessionInfo,
    state: Arc<PhoneCamServerState>,
    shutdown_tx: watch::Sender<bool>,
    server_task: tauri::async_runtime::JoinHandle<()>,
    viewer_task: Option<tauri::async_runtime::JoinHandle<()>>,
    usb_cleanup: Option<UsbCleanup>,
}

/// Deterministically tears down an `ActiveBridge`: invalidates token & drops active phone WS,
/// broadcasts shutdown to all live HTTP/1.1 keep-alive connections, aborts the accept loop,
/// removes any active `adb reverse` tunnel, and emits disconnected status.
fn cleanup_bridge(mut bridge: ActiveBridge) {
    bridge.state.shutdown();
    let _ = bridge.shutdown_tx.send(true);
    bridge.server_task.abort();
    if let Some(vt) = bridge.viewer_task.take() {
        vt.abort();
    }
    if let Some(usb) = bridge.usb_cleanup.take() {
        remove_usb_reverse(&usb.adb_path, &usb.serial, usb.port);
    }
    bridge.state.emit_status(false, None, None);
}

fn spawn_local_viewer_relay(
    state: &Arc<PhoneCamServerState>,
    shutdown_rx: watch::Receiver<bool>,
) -> Result<(String, tauri::async_runtime::JoinHandle<()>), String> {
    let viewer_listener = StdTcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("Failed to bind local viewer relay socket: {e}"))?;
    let viewer_port = viewer_listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect local viewer relay port: {e}"))?
        .port();
    viewer_listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed to configure nonblocking viewer listener: {e}"))?;

    let viewer_ws_url = format!(
        "ws://127.0.0.1:{viewer_port}/viewer-frames?token={}",
        state.viewer_token()
    );
    state.set_viewer_ws_url(viewer_ws_url.clone());

    let viewer_router = build_local_viewer_router(Arc::clone(state));
    let viewer_task =
        tauri::async_runtime::spawn(run_http_server(viewer_listener, viewer_router, shutdown_rx));
    Ok((viewer_ws_url, viewer_task))
}

/// Lifecycle manager for SmartCast's on-demand Wi-Fi QR HTTPS server & Wired USB Android ADB bridge.
/// Only binds a socket while explicitly activated; tears down cleanly on `stop()` or app exit.
pub struct PhoneCamManager {
    inner: Mutex<Option<ActiveBridge>>,
}

impl Default for PhoneCamManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PhoneCamManager {
    fn drop(&mut self) {
        self.stop();
    }
}

impl PhoneCamManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    /// Starts the embedded rustls HTTPS Wi-Fi QR WebRTC bridge on `0.0.0.0:0`.
    pub fn start_wifi_https(
        &self,
        app: &AppHandle,
        cert_dir: &Path,
    ) -> Result<PhoneSessionInfo, String> {
        self.stop();

        let lan_ip = detect_lan_ipv4().ok_or_else(|| {
            "Could not detect a local Wi-Fi or Ethernet IPv4 address. Connect your PC to your local network or use Wired USB Bridge."
                .to_string()
        })?;

        let (cert_pem, key_pem) = load_or_generate_local_tls_cert(cert_dir, Some(lan_ip))?;
        let tls_acceptor = build_tls_acceptor(&cert_pem, &key_pem)?;

        let std_listener = StdTcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))
            .map_err(|e| format!("Failed to bind local Wi-Fi camera server socket: {e}"))?;
        let port = std_listener
            .local_addr()
            .map_err(|e| format!("Failed to inspect local server port: {e}"))?
            .port();
        std_listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to configure nonblocking listener: {e}"))?;

        let token = generate_session_token();
        let url = format!("https://{lan_ip}:{port}/cam?token={token}");
        let qr_svg = render_qr_svg(&url)?;

        let state = Arc::new(PhoneCamServerState::new(
            token.clone(),
            PhoneBridgeMode::WifiQr,
            Some(app.clone()),
        ));
        let router = build_phone_cam_router(Arc::clone(&state));

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (viewer_ws_url, viewer_task) =
            spawn_local_viewer_relay(&state, shutdown_rx.clone())?;
        let server_task = tauri::async_runtime::spawn(run_https_server(
            std_listener,
            tls_acceptor,
            router,
            shutdown_rx,
        ));

        let session = PhoneSessionInfo {
            mode: PhoneBridgeMode::WifiQr,
            url,
            qr_svg,
            token,
            port,
            lan_ip: Some(lan_ip.to_string()),
            device_serial: None,
            phone_connected: false,
            native_stream: false,
            viewer_ws_url: Some(viewer_ws_url),
        };

        let new_bridge = ActiveBridge {
            session: session.clone(),
            state,
            shutdown_tx,
            server_task,
            viewer_task: Some(viewer_task),
            usb_cleanup: None,
        };
        let displaced = match self.inner.lock() {
            Ok(mut guard) => guard.replace(new_bridge),
            Err(_) => {
                cleanup_bridge(new_bridge);
                return Err("PhoneCamManager lock poisoned".to_string());
            }
        };
        if let Some(prev) = displaced {
            cleanup_bridge(prev);
        }

        Ok(session)
    }

    /// Starts the wired USB Android ADB bridge on `127.0.0.1:0` (plain HTTP, zero cert warning in Chrome Android),
    /// configures `adb reverse tcp:<port> tcp:<port>`, and launches the companion page on the phone.
    pub fn start_usb_http(
        &self,
        app: &AppHandle,
        serial: Option<String>,
    ) -> Result<PhoneSessionInfo, String> {
        self.stop();

        let adb_path = find_adb_binary().ok_or_else(|| {
            "ADB (Android Platform-Tools) was not found. Install Android Platform-Tools or place adb.exe in %APPDATA%\\SmartCast\\tools\\."
                .to_string()
        })?;

        let devices = list_adb_devices(&adb_path)?;
        let requested_serial = serial
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let target_device = match requested_serial {
            Some(wanted) => {
                let dev = devices
                    .iter()
                    .find(|d| d.serial == wanted)
                    .ok_or_else(|| format!("Android USB device '{wanted}' is no longer connected."))?;
                match &dev.state {
                    AdbDeviceState::Device => dev.clone(),
                    AdbDeviceState::Unauthorized => {
                        return Err(
                            "Phone USB debugging is unauthorized. Unlock your Android phone, tap 'Allow USB debugging', and retry."
                                .to_string(),
                        );
                    }
                    AdbDeviceState::Offline => {
                        return Err(
                            "Android phone appears offline over USB. Reconnect the USB cable and retry."
                                .to_string(),
                        );
                    }
                    AdbDeviceState::Other(st) => {
                        return Err(format!(
                            "Android device '{wanted}' is in '{st}' mode and cannot be used for camera streaming."
                        ));
                    }
                }
            }
            None => {
                if let Some(ready) = devices
                    .iter()
                    .find(|d| d.state == AdbDeviceState::Device)
                {
                    ready.clone()
                } else if devices
                    .iter()
                    .any(|d| d.state == AdbDeviceState::Unauthorized)
                {
                    return Err(
                        "Android phone detected, but USB debugging is unauthorized. Tap 'Allow USB debugging' on your phone and retry."
                            .to_string(),
                    );
                } else if devices.iter().any(|d| d.state == AdbDeviceState::Offline) {
                    return Err(
                        "Android phone is offline over USB. Unplug and reconnect the cable, then retry."
                            .to_string(),
                    );
                } else {
                    return Err(
                        "No Android phone detected over USB. Connect via USB cable and enable Developer Options -> USB Debugging."
                            .to_string(),
                    );
                }
            }
        };

        let std_listener = StdTcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| format!("Failed to bind local USB bridge socket: {e}"))?;
        let port = std_listener
            .local_addr()
            .map_err(|e| format!("Failed to inspect local USB bridge port: {e}"))?
            .port();
        std_listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to configure nonblocking USB listener: {e}"))?;

        setup_usb_reverse(&adb_path, &target_device.serial, port)?;

        let token = generate_session_token();
        let url = format!("http://127.0.0.1:{port}/cam?token={token}");
        let qr_svg = match render_qr_svg(&url) {
            Ok(svg) => svg,
            Err(err) => {
                remove_usb_reverse(&adb_path, &target_device.serial, port);
                return Err(err);
            }
        };

        let state = Arc::new(PhoneCamServerState::new(
            token.clone(),
            PhoneBridgeMode::UsbBridge,
            Some(app.clone()),
        ));
        let router = build_phone_cam_router(Arc::clone(&state));

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (viewer_ws_url, viewer_task) = match spawn_local_viewer_relay(&state, shutdown_rx.clone())
        {
            Ok(v) => v,
            Err(err) => {
                remove_usb_reverse(&adb_path, &target_device.serial, port);
                return Err(err);
            }
        };
        let server_task =
            tauri::async_runtime::spawn(run_http_server(std_listener, router, shutdown_rx));

        // Prefer SmartCast Android native PcCameraActivity (zero browser overlay blocks); fall back to Chrome.
        let _ = launch_smartcast_android_pc_cam(&adb_path, &target_device.serial, &url);

        let session = PhoneSessionInfo {
            mode: PhoneBridgeMode::UsbBridge,
            url,
            qr_svg,
            token,
            port,
            lan_ip: Some("127.0.0.1".to_string()),
            device_serial: Some(target_device.serial.clone()),
            phone_connected: false,
            native_stream: false,
            viewer_ws_url: Some(viewer_ws_url),
        };

        let new_bridge = ActiveBridge {
            session: session.clone(),
            state,
            shutdown_tx,
            server_task,
            viewer_task: Some(viewer_task),
            usb_cleanup: Some(UsbCleanup {
                adb_path,
                serial: target_device.serial,
                port,
            }),
        };
        let displaced = match self.inner.lock() {
            Ok(mut guard) => guard.replace(new_bridge),
            Err(_) => {
                cleanup_bridge(new_bridge);
                return Err("PhoneCamManager lock poisoned".to_string());
            }
        };
        if let Some(prev) = displaced {
            cleanup_bridge(prev);
        }

        Ok(session)
    }

    /// Rotates the active session token, immediately disconnects any connected phone on the old token,
    /// and returns a refreshed `PhoneSessionInfo` with an updated URL and QR SVG.
    pub fn rotate_token(&self) -> Result<PhoneSessionInfo, String> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| "PhoneCamManager lock poisoned".to_string())?;
        let Some(bridge) = guard.as_mut() else {
            return Err("Phone camera bridge is not running.".to_string());
        };

        let new_token = generate_session_token();
        bridge.state.set_token(new_token.clone());

        let new_url = match bridge.session.mode {
            PhoneBridgeMode::WifiQr => {
                let host = bridge.session.lan_ip.as_deref().unwrap_or("127.0.0.1");
                format!("https://{host}:{}/cam?token={new_token}", bridge.session.port)
            }
            PhoneBridgeMode::UsbBridge => {
                format!(
                    "http://127.0.0.1:{}/cam?token={new_token}",
                    bridge.session.port
                )
            }
        };
        let new_qr_svg = render_qr_svg(&new_url)?;

        bridge.session.token = new_token;
        bridge.session.url = new_url;
        bridge.session.qr_svg = new_qr_svg;
        bridge.session.phone_connected = false;
        bridge.session.native_stream = false;

        Ok(bridge.session.clone())
    }

    /// Forwards a Desktop WebRTC answer or ICE candidate JSON payload to the connected phone WebSocket.
    pub fn send_signal_to_phone(&self, payload: serde_json::Value) -> Result<(), String> {
        let state = {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "PhoneCamManager lock poisoned".to_string())?;
            guard.as_ref().map(|b| Arc::clone(&b.state))
        };
        let Some(state) = state else {
            return Err("Phone camera bridge is not active.".to_string());
        };
        state.send_signal(payload)
    }

    /// Stops any active Wi-Fi or USB phone camera server, disconnects active WebSockets,
    /// invalidates the active token, shuts down live HTTP/1.1 keep-alive connections,
    /// and removes any active `adb reverse` tunnel.
    pub fn stop(&self) {
        let existing = self.inner.lock().ok().and_then(|mut guard| guard.take());
        if let Some(bridge) = existing {
            cleanup_bridge(bridge);
        }
    }

    /// Returns live status for the currently running phone camera bridge, or `None` when stopped.
    pub fn status(&self) -> Option<PhoneSessionInfo> {
        let guard = self.inner.lock().ok()?;
        guard.as_ref().map(|bridge| {
            let mut info = bridge.session.clone();
            info.phone_connected = bridge.state.is_phone_connected();
            info.native_stream = bridge.state.is_native_stream();
            info.viewer_ws_url = bridge.state.viewer_ws_url();
            info
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;
    use uuid::Uuid;

    #[tokio::test]
    async fn test_token_validation_rejects_missing_wrong_or_rotated_tokens() {
        let initial_token = "0123456789ABCDEF0123456789ABCDEF";
        let rotated_token = "FEDCBA9876543210FEDCBA9876543210";

        assert!(validate_token(initial_token, Some(initial_token)));
        assert!(!validate_token(initial_token, None));
        assert!(!validate_token(initial_token, Some("")));
        assert!(!validate_token(initial_token, Some("WRONG")));
        assert!(!validate_token("", Some("")));
        assert!(!validate_token("", Some(initial_token)));

        let state = Arc::new(PhoneCamServerState::new(
            initial_token.to_string(),
            PhoneBridgeMode::WifiQr,
            None,
        ));
        let app = build_phone_cam_router(Arc::clone(&state));

        // GET /cam without token -> 401
        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/cam").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // GET /cam with wrong token -> 401
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/cam?token=WRONGTOKEN")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // GET /ws without token -> 401
        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/ws").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // GET /ws with wrong token -> 401
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ws?token=WRONGTOKEN")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // GET /cam with valid token -> 200 OK containing SmartCast & zero external CDNs
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/cam?token={initial_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body_bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let html = String::from_utf8(body_bytes.to_vec()).unwrap();
        assert!(html.contains("SmartCast"));
        assert!(!html.contains("fonts.googleapis.com"));
        assert!(!html.contains("cdn.jsdelivr.net"));

        // Register a mock active phone socket and rotate token -> active phone MUST be disconnected immediately
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel();
        let (disconnect_tx, mut disconnect_rx) = oneshot::channel();
        assert!(state.register_socket(outbound_tx, disconnect_tx).is_some());
        assert!(state.is_phone_connected());

        // Desktop signal forwarding works while connected
        state
            .send_signal(serde_json::json!({ "type": "answer", "sdp": "v=0" }))
            .expect("send signal to connected phone");
        let forwarded = outbound_rx.recv().await.expect("receive forwarded signal");
        assert!(forwarded.contains("\"type\":\"answer\""));

        // Rotate token -> old socket receives disconnect signal & old token returns 401 on BOTH /cam and /ws
        state.set_token(rotated_token.to_string());
        assert!(!state.is_phone_connected());
        let disconnect_reason = disconnect_rx
            .try_recv()
            .expect("rotating token must disconnect active phone socket");
        assert!(disconnect_reason.contains("rotated"));

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/cam?token={initial_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/ws?token={initial_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // New token works on /cam
        let resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/cam?token={rotated_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[test]
    fn test_local_tls_cert_generation_and_caching() {
        let dir = std::env::temp_dir().join(format!("smartcast-cert-test-{}", Uuid::new_v4()));
        let ip1 = Some(Ipv4Addr::new(192, 168, 1, 42));
        let ip2 = Some(Ipv4Addr::new(192, 168, 1, 99));

        let (cert1, key1) = load_or_generate_local_tls_cert(&dir, ip1).expect("generate cert1");
        let cert1_str = String::from_utf8(cert1.clone()).expect("utf8 cert1");
        let key1_str = String::from_utf8(key1.clone()).expect("utf8 key1");
        assert!(cert1_str.contains("-----BEGIN CERTIFICATE-----"));
        assert!(key1_str.contains("-----BEGIN PRIVATE KEY-----"));

        // Verify generated PEM builds a valid ring-backed rustls TlsAcceptor
        build_tls_acceptor(&cert1, &key1).expect("build rustls TlsAcceptor with ring");

        // Same IP -> loads exact cached cert & key
        let (cert1_cached, key1_cached) =
            load_or_generate_local_tls_cert(&dir, ip1).expect("load cached cert");
        assert_eq!(cert1, cert1_cached);
        assert_eq!(key1, key1_cached);

        // Changed IP -> regenerates cleanly
        let (cert2, key2) = load_or_generate_local_tls_cert(&dir, ip2).expect("regenerate cert2");
        assert_ne!(cert1, cert2);
        assert_ne!(key1, key2);
        assert!(String::from_utf8_lossy(&cert2).contains("-----BEGIN CERTIFICATE-----"));
        build_tls_acceptor(&cert2, &key2).expect("build regenerated rustls TlsAcceptor");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_shutdown_clears_token_disconnects_phone_and_rejects_requests() {
        let token = "11223344556677889900AABBCCDDEEFF";
        let state = Arc::new(PhoneCamServerState::new(
            token.to_string(),
            PhoneBridgeMode::WifiQr,
            None,
        ));
        let app = build_phone_cam_router(Arc::clone(&state));

        // Before shutdown: valid token succeeds on /cam
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/cam?token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Register an active phone socket
        let (outbound_tx, _outbound_rx) = mpsc::unbounded_channel();
        let (disconnect_tx, mut disconnect_rx) = oneshot::channel();
        assert!(state.register_socket(outbound_tx, disconnect_tx).is_some());
        assert!(state.is_phone_connected());

        // Shutdown invalidates token, disconnects active WS, and blocks future registrations
        state.shutdown();
        assert!(state.is_stopped());
        assert!(state.current_token().is_empty());
        assert!(!state.is_phone_connected());
        let reason = disconnect_rx
            .try_recv()
            .expect("shutdown must disconnect active phone socket");
        assert!(reason.contains("Bridge stopped"));

        let (late_out_tx, _late_out_rx) = mpsc::unbounded_channel();
        let (late_disc_tx, _late_disc_rx) = oneshot::channel();
        assert!(state.register_socket(late_out_tx, late_disc_tx).is_none());
        assert!(!state.is_phone_connected());

        // Pooled HTTP/1.1 keep-alive requests with prior token MUST return 401 on BOTH /cam and /ws
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/cam?token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/ws?token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_cleanup_bridge_shuts_down_state_and_fires_watch_signal() {
        let token = "AABBCCDDEEFF00112233445566778899";
        let state = Arc::new(PhoneCamServerState::new(
            token.to_string(),
            PhoneBridgeMode::WifiQr,
            None,
        ));
        let app = build_phone_cam_router(Arc::clone(&state));

        let (outbound_tx, _outbound_rx) = mpsc::unbounded_channel();
        let (disconnect_tx, mut disconnect_rx) = oneshot::channel();
        assert!(state.register_socket(outbound_tx, disconnect_tx).is_some());
        assert!(state.is_phone_connected());

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let mut task_shutdown_rx = shutdown_rx.clone();
        let server_task = tauri::async_runtime::spawn(async move {
            wait_for_shutdown(&mut task_shutdown_rx).await;
        });

        let bridge = ActiveBridge {
            session: PhoneSessionInfo {
                mode: PhoneBridgeMode::WifiQr,
                url: format!("https://192.168.1.42:5555/cam?token={token}"),
                qr_svg: "<svg></svg>".to_string(),
                token: token.to_string(),
                port: 5555,
                lan_ip: Some("192.168.1.42".to_string()),
                device_serial: None,
                phone_connected: true,
                native_stream: false,
                viewer_ws_url: None,
            },
            state: Arc::clone(&state),
            shutdown_tx,
            server_task,
            viewer_task: None,
            usb_cleanup: None,
        };

        cleanup_bridge(bridge);

        assert!(*shutdown_rx.borrow(), "cleanup_bridge must fire shutdown watch signal");
        assert!(state.is_stopped());
        assert!(state.current_token().is_empty());
        assert!(!state.is_phone_connected());
        assert!(disconnect_rx.try_recv().is_ok());

        let resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/cam?token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_ws_native_and_local_viewer_token_guard_and_frame_broadcast() {
        let token = "11223344556677889900AABBCCDDEEFF";
        let state = Arc::new(PhoneCamServerState::new(
            token.to_string(),
            PhoneBridgeMode::WifiQr,
            None,
        ));
        let phone_app = build_phone_cam_router(Arc::clone(&state));
        let viewer_app = build_local_viewer_router(Arc::clone(&state));

        // 1. /ws-native rejects missing or wrong tokens with 401
        let bad_native = phone_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ws-native?token=WRONG")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_native.status(), StatusCode::UNAUTHORIZED);

        // 2. /ws-native with valid token without upgrade header returns 426 Upgrade Required
        let valid_native = phone_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/ws-native?token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(valid_native.status(), StatusCode::UPGRADE_REQUIRED);

        // 3. /viewer-frames rejects wrong token and accepts viewer_token
        let bad_viewer = viewer_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/viewer-frames?token=WRONG")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_viewer.status(), StatusCode::UNAUTHORIZED);

        let valid_viewer = viewer_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/viewer-frames?token={}", state.viewer_token()))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(valid_viewer.status(), StatusCode::UPGRADE_REQUIRED);

        // 4. Native binary JPEG frames broadcast cleanly and ignore oversized/tiny frames
        let mut rx = state.subscribe_native_frames();
        state.publish_native_frame(vec![0xFF, 0xD8, 0x01]); // too small (<16 B), ignored
        let fake_jpeg = vec![0xFFu8; 128];
        state.publish_native_frame(fake_jpeg.clone());
        let received = rx.try_recv().expect("receive broadcast JPEG frame");
        assert_eq!(*received, fake_jpeg);

        // 5. shutdown() immediately invalidates /ws-native and /viewer-frames
        state.shutdown();
        let after_stop = phone_app
            .oneshot(
                Request::builder()
                    .uri(format!("/ws-native?token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(after_stop.status(), StatusCode::UNAUTHORIZED);
    }
}
