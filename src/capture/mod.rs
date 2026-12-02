//! Opt-in client capture hooks that call the generic session lifecycle.
//!
//! Hooks receive client JSON on stdin. They never open transcript paths or
//! scrape chat databases. Checkpoints require a caller-supplied summary file.

use crate::{
    error::LkeError,
    paths::DataPaths,
    storage::{self, AgentAuth},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_HOOK_STDIN_BYTES: usize = 64 * 1024;
const DEFAULT_MIN_INTERVAL_SECS: i64 = 300;
const DEFAULT_MIN_BYTES_DELTA: u64 = 32;
const MAX_STATE_CLIENT_LEN: usize = 32;
const MAX_CLIENT_SESSION_LEN: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureClient {
    Cursor,
    Codex,
    Claude,
}

impl CaptureClient {
    pub fn parse(raw: &str) -> Result<Self, LkeError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cursor" => Ok(Self::Cursor),
            "codex" => Ok(Self::Codex),
            "claude" | "claude-code" | "claude_code" => Ok(Self::Claude),
            _ => Err(LkeError::Input(
                "capture client must be cursor, codex, or claude".into(),
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    pub fn default_token_env(self) -> &'static str {
        match self {
            Self::Cursor => "LKE_CURSOR_TOKEN",
            Self::Codex => "LKE_CODEX_TOKEN",
            Self::Claude => "LKE_CLAUDE_TOKEN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookAction {
    Start,
    Checkpoint,
    End,
    Ignore,
}

#[derive(Debug, Deserialize)]
struct HookEvent {
    #[serde(default)]
    hook_event_name: Option<String>,
    #[serde(default)]
    conversation_id: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    generation_id: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    source: Option<String>,
    #[serde(default)]
    is_background_agent: Option<bool>,
    /// Present on several clients; LKE never opens this path.
    #[serde(default)]
    #[allow(dead_code)]
    transcript_path: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CaptureState {
    client: String,
    client_session_id: String,
    scope_id: String,
    lke_session_id: String,
    latest_sequence: i64,
    last_checkpoint_at: i64,
    last_summary_sha256: Option<String>,
    last_summary_bytes: u64,
    checkpoint_count: u32,
}

#[derive(Debug, Serialize)]
struct HookResult {
    client: String,
    action: String,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    handover_id: Option<String>,
}

pub fn run_hook(client: CaptureClient) -> Result<(), LkeError> {
    let mut stdin = Vec::new();
    std::io::stdin()
        .lock()
        .take((MAX_HOOK_STDIN_BYTES + 1) as u64)
        .read_to_end(&mut stdin)?;
    if stdin.len() > MAX_HOOK_STDIN_BYTES {
        return Err(LkeError::Input(
            "hook stdin exceeds 64 KiB safety bound".into(),
        ));
    }
    let event: HookEvent = if stdin.iter().all(u8::is_ascii_whitespace) {
        HookEvent {
            hook_event_name: None,
            conversation_id: None,
            session_id: None,
            generation_id: None,
            reason: None,
            status: None,
            source: None,
            is_background_agent: None,
            transcript_path: None,
        }
    } else {
        serde_json::from_slice(&stdin).map_err(|_| {
            LkeError::Input("hook stdin must be a JSON object without echoing contents".into())
        })?
    };
    // Explicitly refuse transcript harvesting even if a caller tries to force it.
    if event
        .transcript_path
        .as_deref()
        .is_some_and(|path| !path.trim().is_empty())
    {
        // Documented: field is ignored. Do not open.
    }
    let action = classify_action(client, &event);
    if action == HookAction::Ignore {
        print_result(HookResult {
            client: client.as_str().into(),
            action: "ignore".into(),
            status: "skipped".into(),
            reason: Some("hook event is not a configured LKE capture boundary".into()),
            session_id: None,
            sequence: None,
            checkpoint_id: None,
            handover_id: None,
        })?;
        return Ok(());
    }
    if event.is_background_agent == Some(true) {
        print_result(HookResult {
            client: client.as_str().into(),
            action: action_name(action).into(),
            status: "skipped".into(),
            reason: Some("background agent sessions are ignored by default".into()),
            session_id: None,
            sequence: None,
            checkpoint_id: None,
            handover_id: None,
        })?;
        return Ok(());
    }

    let scope_id = require_env("LKE_CAPTURE_SCOPE")?;
    if scope_id.trim().is_empty() || scope_id.len() > 128 {
        return Err(LkeError::Input(
            "LKE_CAPTURE_SCOPE must be a granted project scope UUID".into(),
        ));
    }
    let token_env = std::env::var("LKE_CAPTURE_TOKEN_ENV")
        .unwrap_or_else(|_| client.default_token_env().to_string());
    if !valid_env_name(&token_env) {
        return Err(LkeError::Input(
            "LKE_CAPTURE_TOKEN_ENV must be a valid environment variable name".into(),
        ));
    }
    let data_paths = DataPaths::resolve()?;
    let auth = authorize(&data_paths, &token_env)?;
    ensure_single_scope_grant(&auth, &scope_id)?;

    let client_session = client_session_id(client, &event)?;
    let state_path = state_file_path(&data_paths, client, &client_session)?;
    let min_interval =
        env_i64("LKE_CAPTURE_MIN_INTERVAL_SECS", DEFAULT_MIN_INTERVAL_SECS)?.clamp(60, 86_400);
    let min_bytes_delta =
        env_u64("LKE_CAPTURE_MIN_BYTES_DELTA", DEFAULT_MIN_BYTES_DELTA)?.clamp(1, 16 * 1024);

    match action {
        HookAction::Start => {
            let goal = std::env::var("LKE_CAPTURE_GOAL").unwrap_or_else(|_| {
                format!(
                    "{} session {}",
                    client.as_str(),
                    truncate(&client_session, 48)
                )
            });
            if goal.trim().is_empty() || goal.len() > 512 {
                return Err(LkeError::Input("LKE_CAPTURE_GOAL is invalid".into()));
            }
            let idem = stable_key(client, &client_session, "start", None);
            let session = storage::session_start(
                &data_paths,
                &auth.agent_id,
                &scope_id,
                &goal,
                None,
                None,
                &idem,
            )?;
            let state = CaptureState {
                client: client.as_str().into(),
                client_session_id: client_session,
                scope_id: scope_id.clone(),
                lke_session_id: session.id.clone(),
                latest_sequence: session.latest_sequence,
                last_checkpoint_at: now_secs()?,
                last_summary_sha256: None,
                last_summary_bytes: 0,
                checkpoint_count: 0,
            };
            write_state(&state_path, &state)?;
            print_result(HookResult {
                client: client.as_str().into(),
                action: "start".into(),
                status: "ok".into(),
                reason: None,
                session_id: Some(session.id),
                sequence: Some(session.latest_sequence),
                checkpoint_id: None,
                handover_id: None,
            })?;
        }
        HookAction::Checkpoint => {
            let mut state = load_or_bootstrap_state(
                &data_paths,
                &auth,
                client,
                &scope_id,
                &client_session,
                &state_path,
            )?;
            let summary_path = require_env("LKE_CAPTURE_SUMMARY")?;
            let (summary, summary_bytes, summary_sha) =
                match load_summary_if_present(&summary_path)? {
                    Some(value) => value,
                    None => {
                        print_result(HookResult {
                            client: client.as_str().into(),
                            action: "checkpoint".into(),
                            status: "skipped".into(),
                            reason: Some(
                                "summary file missing; write a bounded summary then retry".into(),
                            ),
                            session_id: Some(state.lke_session_id),
                            sequence: Some(state.latest_sequence),
                            checkpoint_id: None,
                            handover_id: None,
                        })?;
                        return Ok(());
                    }
                };
            if !cadence_allows(
                &state,
                now_secs()?,
                summary_bytes,
                &summary_sha,
                min_interval,
                min_bytes_delta,
            ) {
                print_result(HookResult {
                    client: client.as_str().into(),
                    action: "checkpoint".into(),
                    status: "skipped".into(),
                    reason: Some(
                        "checkpoint deferred by time/size cadence; no transcript harvest".into(),
                    ),
                    session_id: Some(state.lke_session_id.clone()),
                    sequence: Some(state.latest_sequence),
                    checkpoint_id: None,
                    handover_id: None,
                })?;
                return Ok(());
            }
            let idem = stable_key(
                client,
                &client_session,
                "checkpoint",
                Some(state.latest_sequence),
            );
            let checkpoint = storage::session_checkpoint(
                &data_paths,
                &auth.agent_id,
                &scope_id,
                &state.lke_session_id,
                state.latest_sequence,
                &summary,
                &idem,
            )?;
            state.latest_sequence = checkpoint.sequence;
            state.last_checkpoint_at = now_secs()?;
            state.last_summary_sha256 = Some(summary_sha);
            state.last_summary_bytes = summary_bytes;
            state.checkpoint_count = state.checkpoint_count.saturating_add(1);
            write_state(&state_path, &state)?;
            print_result(HookResult {
                client: client.as_str().into(),
                action: "checkpoint".into(),
                status: "ok".into(),
                reason: None,
                session_id: Some(checkpoint.session_id),
                sequence: Some(checkpoint.sequence),
                checkpoint_id: Some(checkpoint.id),
                handover_id: None,
            })?;
        }
        HookAction::End => {
            let mut state = match read_state(&state_path)? {
                Some(state) => state,
                None => {
                    print_result(HookResult {
                        client: client.as_str().into(),
                        action: "end".into(),
                        status: "skipped".into(),
                        reason: Some("no active LKE capture state for this client session".into()),
                        session_id: None,
                        sequence: None,
                        checkpoint_id: None,
                        handover_id: None,
                    })?;
                    return Ok(());
                }
            };
            if state.scope_id != scope_id {
                return Err(LkeError::Forbidden(
                    "capture state scope does not match LKE_CAPTURE_SCOPE".into(),
                ));
            }
            let summary_path = require_env("LKE_CAPTURE_SUMMARY")?;
            let (summary, _, _) = match load_summary_if_present(&summary_path)? {
                Some(value) => value,
                None => {
                    print_result(HookResult {
                        client: client.as_str().into(),
                        action: "end".into(),
                        status: "skipped".into(),
                        reason: Some(
                            "final summary file missing; end refused without harvesting transcripts"
                                .into(),
                        ),
                        session_id: Some(state.lke_session_id),
                        sequence: Some(state.latest_sequence),
                        checkpoint_id: None,
                        handover_id: None,
                    })?;
                    return Ok(());
                }
            };
            let end_state = match event.reason.as_deref().or(event.status.as_deref()) {
                Some("completed") | Some("complete") | Some("success") => "complete",
                _ => "partial",
            };
            let idem = stable_key(client, &client_session, "end", Some(state.latest_sequence));
            let result = storage::session_end(
                &data_paths,
                &auth.agent_id,
                storage::SessionEndRequest {
                    scope_id: scope_id.clone(),
                    session_id: state.lke_session_id.clone(),
                    expected_sequence: state.latest_sequence,
                    summary,
                    state: end_state.into(),
                    idempotency_key: idem,
                },
            )?;
            state.latest_sequence = result.sequence;
            let _ = fs::remove_file(&state_path);
            print_result(HookResult {
                client: client.as_str().into(),
                action: "end".into(),
                status: "ok".into(),
                reason: None,
                session_id: Some(result.session_id),
                sequence: Some(result.sequence),
                checkpoint_id: Some(result.checkpoint_id),
                handover_id: Some(result.handover_id),
            })?;
        }
        HookAction::Ignore => unreachable!(),
    }
    Ok(())
}

pub fn print_adapter_template(client: CaptureClient) -> Result<(), LkeError> {
    let body = match client {
        CaptureClient::Cursor => include_str!("../../adapters/cursor/hooks.json.example"),
        CaptureClient::Codex => include_str!("../../adapters/codex/hooks.json.example"),
        CaptureClient::Claude => include_str!("../../adapters/claude/settings.hooks.json.example"),
    };
    print!("{body}");
    Ok(())
}

fn classify_action(client: CaptureClient, event: &HookEvent) -> HookAction {
    let name = event
        .hook_event_name
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match client {
        CaptureClient::Cursor => match name.as_str() {
            "sessionstart" => HookAction::Start,
            "precompact" | "stop" => HookAction::Checkpoint,
            "sessionend" => HookAction::End,
            _ => HookAction::Ignore,
        },
        CaptureClient::Codex | CaptureClient::Claude => match name.as_str() {
            "sessionstart" => HookAction::Start,
            "precompact" | "stop" => HookAction::Checkpoint,
            "sessionend" => HookAction::End,
            _ => HookAction::Ignore,
        },
    }
}

fn action_name(action: HookAction) -> &'static str {
    match action {
        HookAction::Start => "start",
        HookAction::Checkpoint => "checkpoint",
        HookAction::End => "end",
        HookAction::Ignore => "ignore",
    }
}

fn client_session_id(client: CaptureClient, event: &HookEvent) -> Result<String, LkeError> {
    let raw = event
        .conversation_id
        .as_deref()
        .or(event.session_id.as_deref())
        .or(event.generation_id.as_deref())
        .unwrap_or("")
        .trim();
    if raw.is_empty() || raw.len() > MAX_CLIENT_SESSION_LEN {
        return Err(LkeError::Input(format!(
            "{} hook requires conversation_id or session_id",
            client.as_str()
        )));
    }
    if !raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c))
    {
        return Err(LkeError::Input(
            "client session id contains unsupported characters".into(),
        ));
    }
    Ok(raw.to_string())
}

fn ensure_single_scope_grant(auth: &AgentAuth, scope_id: &str) -> Result<(), LkeError> {
    let matching = auth
        .grants
        .iter()
        .filter(|grant| grant.scope_id == scope_id && grant.can_write)
        .count();
    if matching == 0 {
        return Err(LkeError::Forbidden(
            "agent credential lacks write grant for LKE_CAPTURE_SCOPE".into(),
        ));
    }
    // One granted scope per hook process: refuse credentials that also write elsewhere.
    let extra_writes = auth
        .grants
        .iter()
        .filter(|grant| grant.can_write && grant.scope_id != scope_id)
        .count();
    if extra_writes > 0 {
        return Err(LkeError::Forbidden(
            "capture hooks require a credential with exactly one write scope".into(),
        ));
    }
    Ok(())
}

fn authorize(data_paths: &DataPaths, token_env_name: &str) -> Result<AgentAuth, LkeError> {
    let token = std::env::var(token_env_name).map_err(|_| {
        LkeError::Input(format!(
            "agent token environment variable {token_env_name} is not set"
        ))
    })?;
    storage::authorize_agent(data_paths, &token)
}

fn load_or_bootstrap_state(
    data_paths: &DataPaths,
    auth: &AgentAuth,
    client: CaptureClient,
    scope_id: &str,
    client_session: &str,
    state_path: &Path,
) -> Result<CaptureState, LkeError> {
    if let Some(state) = read_state(state_path)? {
        if state.scope_id != scope_id {
            return Err(LkeError::Forbidden(
                "capture state scope does not match LKE_CAPTURE_SCOPE".into(),
            ));
        }
        return Ok(state);
    }
    let goal = std::env::var("LKE_CAPTURE_GOAL").unwrap_or_else(|_| {
        format!(
            "{} session {} (late start)",
            client.as_str(),
            truncate(client_session, 48)
        )
    });
    let idem = stable_key(client, client_session, "start", None);
    let session = storage::session_start(
        data_paths,
        &auth.agent_id,
        scope_id,
        &goal,
        None,
        None,
        &idem,
    )?;
    let state = CaptureState {
        client: client.as_str().into(),
        client_session_id: client_session.into(),
        scope_id: scope_id.into(),
        lke_session_id: session.id,
        latest_sequence: session.latest_sequence,
        last_checkpoint_at: 0,
        last_summary_sha256: None,
        last_summary_bytes: 0,
        checkpoint_count: 0,
    };
    write_state(state_path, &state)?;
    Ok(state)
}

fn cadence_allows(
    state: &CaptureState,
    now: i64,
    summary_bytes: u64,
    summary_sha: &str,
    min_interval: i64,
    min_bytes_delta: u64,
) -> bool {
    if state.checkpoint_count == 0 {
        return true;
    }
    if state
        .last_summary_sha256
        .as_deref()
        .is_some_and(|previous| previous == summary_sha)
    {
        return false;
    }
    let elapsed = now.saturating_sub(state.last_checkpoint_at);
    let grown = summary_bytes.abs_diff(state.last_summary_bytes) >= min_bytes_delta;
    elapsed >= min_interval || grown
}

fn load_summary_if_present(
    path: &str,
) -> Result<Option<(serde_json::Value, u64, String)>, LkeError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(LkeError::Io(error)),
    };
    if !metadata.file_type().is_file() {
        return Err(LkeError::Input(
            "session summary must be a regular file, not a symlink".into(),
        ));
    }
    let mut input = Vec::new();
    fs::File::open(path)?
        .take(16 * 1024 + 1)
        .read_to_end(&mut input)?;
    if input.len() > 16 * 1024 {
        return Err(LkeError::Input(
            "session summary input exceeds 16 KiB".into(),
        ));
    }
    let value: serde_json::Value = serde_json::from_slice(&input)
        .map_err(|_| LkeError::Input("session summary must be valid JSON object text".into()))?;
    let digest = format!("{:x}", Sha256::digest(&input));
    Ok(Some((value, input.len() as u64, digest)))
}

fn state_file_path(
    data_paths: &DataPaths,
    client: CaptureClient,
    client_session: &str,
) -> Result<PathBuf, LkeError> {
    let safe_client = client.as_str();
    if safe_client.len() > MAX_STATE_CLIENT_LEN {
        return Err(LkeError::Input("client name too long".into()));
    }
    let digest = format!("{:x}", Sha256::digest(client_session.as_bytes()));
    let dir = data_paths.run.join("capture").join(safe_client);
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir.join(format!("{digest}.json")))
}

fn read_state(path: &Path) -> Result<Option<CaptureState>, LkeError> {
    match fs::read(path) {
        Ok(bytes) => {
            if bytes.len() > 16 * 1024 {
                return Err(LkeError::Integrity(
                    "capture state file exceeds safety bound".into(),
                ));
            }
            Ok(Some(serde_json::from_slice(&bytes)?))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(LkeError::Io(error)),
    }
}

fn write_state(path: &Path, state: &CaptureState) -> Result<(), LkeError> {
    let content = serde_json::to_vec_pretty(state)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(tmp, path)?;
    Ok(())
}

fn stable_key(
    client: CaptureClient,
    client_session: &str,
    phase: &str,
    sequence: Option<i64>,
) -> String {
    match sequence {
        Some(sequence) => format!(
            "hook:{}:{}:{}:{}",
            client.as_str(),
            truncate(client_session, 48),
            phase,
            sequence
        ),
        None => format!(
            "hook:{}:{}:{}",
            client.as_str(),
            truncate(client_session, 48),
            phase
        ),
    }
}

fn require_env(name: &str) -> Result<String, LkeError> {
    std::env::var(name).map_err(|_| LkeError::Input(format!("{name} is not set")))
}

fn env_i64(name: &str, default: i64) -> Result<i64, LkeError> {
    match std::env::var(name) {
        Ok(value) => value
            .parse::<i64>()
            .map_err(|_| LkeError::Input(format!("{name} must be an integer"))),
        Err(_) => Ok(default),
    }
}

fn env_u64(name: &str, default: u64) -> Result<u64, LkeError> {
    match std::env::var(name) {
        Ok(value) => value
            .parse::<u64>()
            .map_err(|_| LkeError::Input(format!("{name} must be a non-negative integer"))),
        Err(_) => Ok(default),
    }
}

fn now_secs() -> Result<i64, LkeError> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| LkeError::Integrity(error.to_string()))?
        .as_secs() as i64)
}

fn truncate(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

fn valid_env_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 128
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn print_result(result: HookResult) -> Result<(), LkeError> {
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
