use crate::errors::{Result, app_error, http_error};
use crate::providers::models::{
    PanelAccount, PanelServer, PanelServerLimits, PanelServerResources, PanelUser,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const MAX_RESPONSE_BYTES: usize = 1_048_576;
const MAX_IN_FLIGHT_PANEL_REQUESTS: usize = 16;
static PANEL_REQUESTS: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(MAX_IN_FLIGHT_PANEL_REQUESTS);

async fn acquire_panel_request() -> Result<tokio::sync::SemaphorePermit<'static>> {
    tokio::time::timeout(Duration::from_secs(5), PANEL_REQUESTS.acquire())
        .await
        .map_err(|_| app_error("api_busy", "Trop de requêtes simultanées vers les panels."))?
        .map_err(|_| app_error("api_busy", "Le service de requêtes panel est indisponible."))
}

const MAX_COOLDOWN_ORIGINS: usize = 128;
const MAX_RETRY_AFTER_SECONDS: u64 = 300;
const DEFAULT_RETRY_AFTER_SECONDS: u64 = 5;

#[derive(Default)]
struct PanelCooldowns {
    deadlines: HashMap<String, Instant>,
    // If the bounded map is full, conservatively throttle all new requests
    // rather than evicting an active server-specified cooldown.
    overflow_deadline: Option<Instant>,
}

impl PanelCooldowns {
    fn prune(&mut self, now: Instant) {
        self.deadlines.retain(|_, deadline| *deadline > now);
        if self
            .overflow_deadline
            .is_some_and(|deadline| deadline <= now)
        {
            self.overflow_deadline = None;
        }
    }

    fn remaining(&mut self, origin: &str, now: Instant) -> Option<Duration> {
        self.prune(now);
        self.deadlines
            .get(origin)
            .copied()
            .into_iter()
            .chain(self.overflow_deadline)
            .max()
            .and_then(|deadline| deadline.checked_duration_since(now))
    }

    fn record(&mut self, origin: &str, now: Instant, delay: Duration) {
        self.prune(now);
        let deadline = now + delay;
        if let Some(existing) = self.deadlines.get_mut(origin) {
            *existing = (*existing).max(deadline);
        } else if self.deadlines.len() < MAX_COOLDOWN_ORIGINS {
            self.deadlines.insert(origin.to_owned(), deadline);
        } else {
            self.overflow_deadline = Some(
                self.overflow_deadline
                    .map_or(deadline, |old| old.max(deadline)),
            );
        }
    }
}

static PANEL_COOLDOWNS: LazyLock<Mutex<PanelCooldowns>> =
    LazyLock::new(|| Mutex::new(PanelCooldowns::default()));

fn retry_after_delay(header: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> Duration {
    let seconds = header
        .and_then(|raw| {
            let value = raw.trim();
            if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
                // An overflowing decimal value still asks for a very long delay.
                return Some(value.parse::<u64>().unwrap_or(u64::MAX));
            }
            let date = chrono::DateTime::parse_from_rfc2822(value).ok()?;
            Some(
                date.with_timezone(&chrono::Utc)
                    .signed_duration_since(now)
                    .num_seconds()
                    .max(0) as u64,
            )
        })
        .unwrap_or(DEFAULT_RETRY_AFTER_SECONDS);
    Duration::from_secs(seconds.clamp(1, MAX_RETRY_AFTER_SECONDS))
}

fn panel_origin(base_url: &str, allow_local: bool) -> Result<String> {
    Ok(
        crate::security::url::validate_panel_url(base_url, allow_local)?
            .origin()
            .ascii_serialization(),
    )
}

fn check_panel_cooldown(origin: &str) -> Result<()> {
    let mut cooldowns = PANEL_COOLDOWNS
        .lock()
        .map_err(|_| app_error("api_busy", "Gestionnaire de limites API indisponible."))?;
    if let Some(remaining) = cooldowns.remaining(origin, Instant::now()) {
        let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
        return Err(app_error(
            "api_panel_cooldown",
            format!("Le panel limite les requêtes. Réessayez dans {seconds} s."),
        ));
    }
    Ok(())
}

fn record_panel_rate_limit(origin: &str, response: &reqwest::Response) -> Result<()> {
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let header = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        let delay = retry_after_delay(header, chrono::Utc::now());
        PANEL_COOLDOWNS
            .lock()
            .map_err(|_| app_error("api_busy", "Gestionnaire de limites API indisponible."))?
            .record(origin, Instant::now(), delay);
    }
    Ok(())
}

/// Use the same documented JSON headers on GET, POST and DELETE.
/// The bearer token is attached only by ApiClient::send_json, never logged.
fn standard_panel_headers(accept: &str) -> Result<reqwest::header::HeaderMap> {
    use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT};
    let mime = HeaderValue::from_str(accept).map_err(|_| {
        app_error(
            "api_config",
            "Le type de réponse attendu pour ce panel est invalide.",
        )
    })?;
    let agent = HeaderValue::from_str(&format!(
        "HebergTonServ-Desktop/{}",
        env!("CARGO_PKG_VERSION")
    ))
    .map_err(|_| app_error("api_config", "User-Agent invalide."))?;
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, mime);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(USER_AGENT, agent);
    Ok(headers)
}

fn append_bounded_response_chunk(out: &mut Vec<u8>, chunk: &[u8]) -> Result<()> {
    if chunk.len() > MAX_RESPONSE_BYTES.saturating_sub(out.len()) {
        return Err(app_error(
            "api_response_too_large",
            "Réponse du panneau trop volumineuse.",
        ));
    }
    out.extend_from_slice(chunk);
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelListResponse<T> {
    #[serde(default)]
    pub data: Vec<T>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PaginationMeta {
    #[serde(default)]
    pub pagination: Pagination,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Pagination {
    #[serde(default)]
    pub total_pages: u64,
    #[serde(default)]
    pub current_page: u64,
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub links: PaginationLinks,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PaginationLinks {
    #[serde(default)]
    pub next: Option<String>,
}

fn server_string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        value.get(key).and_then(|item| {
            item.as_str()
                .map(str::to_owned)
                .or_else(|| item.as_u64().map(|n| n.to_string()))
        })
    })
}

fn value_u64(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|key| {
        value.get(key).and_then(|item| {
            item.as_u64()
                .or_else(|| item.as_str().and_then(|string| string.parse().ok()))
        })
    })
}

fn value_f64(value: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| {
        value.get(key).and_then(|item| {
            item.as_f64()
                .or_else(|| item.as_str().and_then(|string| string.parse().ok()))
        })
    })
}

fn server_connect_address(attrs: &Value) -> Option<String> {
    let allocations = attrs
        .get("relationships")?
        .get("allocations")?
        .get("data")?
        .as_array()?;
    let allocation = allocations
        .iter()
        .find(|allocation| {
            allocation
                .get("attributes")
                .and_then(|attributes| {
                    attributes
                        .get("is_default")
                        .or_else(|| attributes.get("primary"))
                })
                .and_then(Value::as_bool)
                == Some(true)
        })
        .or_else(|| allocations.first())?;
    let allocation = allocation.get("attributes").unwrap_or(allocation);
    let host = server_string(allocation, &["ip_alias", "ip"])?;
    let port = server_string(allocation, &["port"])?;
    Some(format!("{host}:{port}"))
}

fn parse_server_resources(value: Value) -> Result<PanelServerResources> {
    let attrs = value.get("attributes").unwrap_or(&value);
    // Wisp uses status/proc/query; Pterodactyl uses attributes.current_state/resources.
    // An unknown successful payload must not silently become an all-empty "unknown" card.
    let is_wisp = ["proc", "process", "status", "query"]
        .iter()
        .any(|key| attrs.get(key).is_some());
    let is_pterodactyl = ["current_state", "resources", "is_suspended"]
        .iter()
        .any(|key| attrs.get(key).is_some());
    if !is_wisp && !is_pterodactyl {
        return Err(app_error(
            "api_invalid_response",
            "Le panel a renvoyé un format de ressources non reconnu.",
        ));
    }
    let proc = attrs.get("proc").unwrap_or(&Value::Null);
    let process = attrs.get("process").unwrap_or(&Value::Null);
    let memory = proc.get("memory").unwrap_or(&Value::Null);
    let cpu = proc.get("cpu").unwrap_or(&Value::Null);
    let disk = proc.get("disk").unwrap_or(&Value::Null);
    let resources = attrs.get("resources").unwrap_or(&Value::Null);
    let query = attrs.get("query").unwrap_or(&Value::Null);
    let state = server_string(attrs, &["current_state", "state"])
        .or_else(|| server_string(attrs, &["status"]))
        .map(|status| match status.trim().to_ascii_lowercase().as_str() {
            "1" | "on" | "started" | "online" => "running".to_string(),
            "0" | "off" | "stopped" => "offline".to_string(),
            other => other.to_string(),
        });
    let query_raw = query.get("raw").unwrap_or(&Value::Null);
    let gamespy = query_raw.get("gamespy").unwrap_or(&Value::Null);
    let vanilla = query_raw.get("vanilla").unwrap_or(&Value::Null);
    let players = query
        .get("players")
        .and_then(Value::as_array)
        .map(|players| players.len() as u64)
        .or_else(|| value_u64(query, &["numplayers", "players"]))
        .or_else(|| value_u64(gamespy.get("raw").unwrap_or(gamespy), &["numplayers"]))
        .or_else(|| {
            value_u64(
                vanilla
                    .get("raw")
                    .and_then(|v| v.get("players"))
                    .unwrap_or(&Value::Null),
                &["online"],
            )
        });
    let max_players = value_u64(query, &["maxplayers", "max_players"])
        .or_else(|| value_u64(gamespy, &["maxplayers"]))
        .or_else(|| value_u64(vanilla, &["maxplayers"]))
        .or_else(|| {
            value_u64(
                vanilla
                    .get("raw")
                    .and_then(|v| v.get("players"))
                    .unwrap_or(&Value::Null),
                &["max"],
            )
        });
    let interfaces = proc.get("network").and_then(Value::as_object);
    let network_rx = value_u64(
        process.get("network").unwrap_or(&Value::Null),
        &["rx_bytes"],
    )
    .or_else(|| {
        interfaces.and_then(|interfaces| {
            interfaces
                .values()
                .filter_map(|iface| value_u64(iface, &["rx_bytes"]))
                .reduce(u64::saturating_add)
        })
    });
    let network_tx = value_u64(
        process.get("network").unwrap_or(&Value::Null),
        &["tx_bytes"],
    )
    .or_else(|| {
        interfaces.and_then(|interfaces| {
            interfaces
                .values()
                .filter_map(|iface| value_u64(iface, &["tx_bytes"]))
                .reduce(u64::saturating_add)
        })
    });
    let connect_address = server_string(query, &["connect"]).or_else(|| {
        let host = server_string(query, &["hostip", "ip"])?;
        let port = server_string(query, &["hostport", "port"])?;
        Some(format!("{host}:{port}"))
    });

    Ok(PanelServerResources {
        state,
        suspended: attrs
            .get("is_suspended")
            .or_else(|| attrs.get("suspended"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        memory_used_bytes: value_u64(resources, &["memory_bytes"])
            .or_else(|| value_u64(memory, &["total", "used"]))
            .or_else(|| value_u64(process, &["memory_used"])),
        memory_limit_bytes: value_u64(memory, &["limit"]),
        cpu_percent: value_f64(resources, &["cpu_absolute"])
            .or_else(|| value_f64(cpu, &["total", "used"]))
            .or_else(|| value_f64(process, &["cpu_used"])),
        cpu_limit_percent: value_f64(cpu, &["limit"]),
        disk_used_bytes: value_u64(resources, &["disk_bytes"])
            .or_else(|| value_u64(disk, &["used", "total"]))
            .or_else(|| value_u64(process, &["disk_used"])),
        disk_limit_bytes: value_u64(resources, &["disk_limit_bytes"]).or_else(|| {
            value_u64(disk, &["limit"]).map(|limit_mib| limit_mib.saturating_mul(1024 * 1024))
        }),
        network_rx_bytes: value_u64(resources, &["network_rx_bytes"]).or(network_rx),
        network_tx_bytes: value_u64(resources, &["network_tx_bytes"]).or(network_tx),
        uptime_ms: value_u64(resources, &["uptime"]),
        players,
        max_players,
        connect_address,
    })
}

/// WISP's configurable egg thumbnails are separate from Docker container
/// images. Extract only explicit image-art fields, including common relationship
/// wrappers. Unknown panel versions simply return None.
fn thumbnail_field(value: &Value) -> Option<String> {
    let attrs = value.get("attributes").unwrap_or(value);
    for key in [
        "thumbnail_url",
        "thumbnailUrl",
        "thumbnail",
        "banner_url",
        "bannerUrl",
        "banner",
        "background_url",
        "backgroundUrl",
        "background",
    ] {
        let Some(candidate) = attrs.get(key) else {
            continue;
        };
        let text = candidate
            .as_str()
            .or_else(|| candidate.get("url").and_then(Value::as_str))
            .or_else(|| candidate.get("src").and_then(Value::as_str))
            .or_else(|| candidate.get("path").and_then(Value::as_str));
        if let Some(text) = text {
            let text = text.trim();
            if !text.is_empty() && text.len() <= 2048 {
                return Some(text.to_string());
            }
        }
    }
    None
}

fn server_thumbnail(value: &Value) -> Option<String> {
    let attrs = value.get("attributes").unwrap_or(value);
    let relationships = attrs.get("relationships").unwrap_or(&Value::Null);
    thumbnail_field(attrs)
        .or_else(|| attrs.get("egg").and_then(thumbnail_field))
        .or_else(|| attrs.get("egg_data").and_then(thumbnail_field))
        .or_else(|| relationships.get("egg").and_then(thumbnail_field))
        .or_else(|| {
            relationships
                .get("egg")
                .and_then(|value| value.get("data"))
                .and_then(thumbnail_field)
        })
        .or_else(|| attrs.get("meta").and_then(thumbnail_field))
}

fn parse_server(value: Value) -> Result<PanelServer> {
    let attrs = value.get("attributes").unwrap_or(&value);
    let id = server_string(attrs, &["uuid", "id"]).ok_or_else(|| {
        app_error(
            "api_invalid_response",
            "Un serveur ne contient pas d'identifiant.",
        )
    })?;
    let identifier = server_string(attrs, &["identifier", "uuid_short", "uuidShort"])
        .unwrap_or_else(|| id.clone());
    let limits = attrs.get("limits").cloned().unwrap_or(Value::Null);
    let mut limits: PanelServerLimits = serde_json::from_value(limits).unwrap_or_default();
    if (limits.databases.is_none() || limits.allocations.is_none() || limits.backups.is_none())
        && let Some(feature_limits) = attrs.get("feature_limits")
    {
        let feature_limits: PanelServerLimits =
            serde_json::from_value(feature_limits.clone()).unwrap_or_default();
        limits.databases = limits.databases.or(feature_limits.databases);
        limits.allocations = limits.allocations.or(feature_limits.allocations);
        limits.backups = limits.backups.or(feature_limits.backups);
    }
    let included = attrs.get("relationships").unwrap_or(&Value::Null);
    let node = server_string(attrs, &["node"]).or_else(|| {
        included
            .get("node")
            .and_then(|v| v.get("attributes"))
            .and_then(|v| server_string(v, &["name"]))
    });
    let egg = server_string(attrs, &["egg", "image"]).or_else(|| {
        included
            .get("egg")
            .and_then(|value| value.get("data").or(Some(value)))
            .and_then(|value| value.get("attributes"))
            .and_then(|value| server_string(value, &["name"]))
    });
    let name = server_string(attrs, &["name"]).unwrap_or_else(|| identifier.clone());
    Ok(PanelServer {
        id,
        identifier,
        name,
        description: attrs
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
        status: server_string(attrs, &["status", "current_state", "state"]),
        node,
        connect_address: server_connect_address(attrs),
        suspended: attrs
            .get("is_suspended")
            .or_else(|| attrs.get("suspended"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        installing: attrs
            .get("is_installing")
            .or_else(|| attrs.get("installing"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        egg,
        thumbnail_url: server_thumbnail(&value),
        limits,
    })
}

pub struct ApiClient {
    pub base_url: String,
    pub token: String,
    pub accept: String,
    pub allow_local: bool,
}

// Keep authorization failures distinct from missing provider endpoints. A 401
// must never be interpreted as permission to retry with another API route.
fn http_error_code(status: reqwest::StatusCode) -> &'static str {
    match status.as_u16() {
        401 => "api_auth_failed",
        403 => "api_forbidden",
        404 => "api_not_found",
        400 | 422 => "api_validation_error",
        429 => "api_rate_limited",
        _ => "api_error",
    }
}

fn fallback_to_pterodactyl(error_code: &str) -> bool {
    matches!(
        error_code,
        "api_not_found" | "api_invalid_response" | "api_error"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountApi {
    Wisp,
    PterodactylV1,
    PterodactylV2,
}

fn parse_account_user(value: Value) -> Result<Option<PanelUser>> {
    let candidate = value
        .get("user")
        .or_else(|| value.get("data").filter(|data| data.is_object()))
        .unwrap_or(&value);
    if candidate.is_null() {
        return Ok(None);
    }

    let user = if candidate.get("attributes").is_some() {
        serde_json::from_value::<PanelUser>(candidate.clone())
    } else {
        serde_json::from_value::<PanelUser>(serde_json::json!({ "attributes": candidate }))
    }
    .map_err(|_| {
        app_error(
            "api_invalid_response",
            "Le format du compte renvoyé par le panel n'est pas reconnu.",
        )
    })?;

    let attributes = &user.attributes;
    if attributes.id.is_none()
        && attributes
            .username
            .as_deref()
            .unwrap_or_default()
            .is_empty()
        && attributes.email.as_deref().unwrap_or_default().is_empty()
    {
        return Ok(None);
    }
    Ok(Some(user))
}

fn account_from_user(user: PanelUser) -> Result<PanelAccount> {
    let attributes = user.attributes;
    let username = attributes.username.unwrap_or_default();
    let email = attributes.email.unwrap_or_default();
    let display_name = if attributes.first_name.is_some() || attributes.last_name.is_some() {
        format!(
            "{} {}",
            attributes.first_name.as_deref().unwrap_or(""),
            attributes.last_name.as_deref().unwrap_or("")
        )
        .trim()
        .to_string()
    } else if !username.is_empty() {
        username.clone()
    } else {
        email.clone()
    };
    if display_name.is_empty() {
        return Err(app_error(
            "api_invalid_response",
            "Le panel a répondu sans identifiant de compte exploitable.",
        ));
    }
    Ok(PanelAccount {
        id: attributes.id.unwrap_or(0),
        username,
        email,
        display_name,
        admin: attributes.root_admin.unwrap_or(false) || attributes.admin.unwrap_or(false),
    })
}

fn deserialize_success<T: DeserializeOwned>(
    status: reqwest::StatusCode,
    bytes: &[u8],
) -> Result<T> {
    // Several panel delete/revoke endpoints correctly return HTTP 204 with no
    // JSON body. serde_json::Value accepts null, but strict structures do not.
    let body = if status == reqwest::StatusCode::NO_CONTENT && bytes.is_empty() {
        b"null".as_slice()
    } else {
        bytes
    };
    serde_json::from_slice(body).map_err(|_| {
        app_error(
            "api_invalid_response",
            "Réponse de l'API du panneau illisible.",
        )
    })
}

/// Preserve structured panel API errors. A JSON object cannot be
/// deserialized as a borrowed byte slice and then parsed a second time.
fn parse_panel_error_detail(status: reqwest::StatusCode, bytes: &[u8]) -> String {
    let error_value: Option<Value> = serde_json::from_slice(bytes).ok();
    error_value
        .as_ref()
        .and_then(|value| value.get("message").and_then(Value::as_str))
        .or_else(|| {
            error_value
                .as_ref()
                .and_then(|value| value.get("errors").and_then(Value::as_array))
                .and_then(|errors| errors.first())
                .and_then(|error| error.get("detail").and_then(Value::as_str))
        })
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Réponse HTTP {status}"))
}

/// Only hardcoded categories reach the journal; paths may include private server IDs.
fn api_operation(path: &str, accept: &str) -> &'static str {
    let wisp = accept.contains("vnd.wisp");
    let category = if path.contains("/websocket") {
        0
    } else if path.contains("/databases") {
        6
    } else if path.contains("/files") {
        7
    } else if path.contains("/subusers") || path.contains("/users") {
        8
    } else if path.contains("/resources") {
        1
    } else if path.starts_with("/api/client/servers") {
        2
    } else if path.contains("/auth/") || path.contains("/account") {
        3
    } else if path.contains("/api/client/") {
        4
    } else {
        5
    };
    match (wisp, category) {
        (true, 0) => "wisp_console_credentials",
        (false, 0) => "pterodactyl_console_credentials",
        (true, 1) => "wisp_resources",
        (false, 1) => "pterodactyl_resources",
        (true, 2) => "wisp_servers",
        (false, 2) => "pterodactyl_servers",
        (true, 3) => "wisp_account",
        (false, 3) => "pterodactyl_account",
        (true, 4) => "wisp_client_api",
        (false, 4) => "pterodactyl_client_api",
        (true, 6) => "wisp_databases",
        (false, 6) => "pterodactyl_databases",
        (true, 7) => "wisp_files",
        (false, 7) => "pterodactyl_files",
        (true, 8) => "wisp_subusers",
        (false, 8) => "pterodactyl_subusers",
        (true, _) => "wisp_other_api",
        (false, _) => "pterodactyl_other_api",
    }
}

impl ApiClient {
    pub fn new(base_url: &str, token: &str, accept: &str, allow_local: bool) -> Result<Self> {
        if base_url.trim().is_empty() {
            return Err(app_error("api_config", "L'URL du panneau est requise."));
        }
        if token.trim().is_empty() {
            return Err(app_error(
                "api_token",
                "Le jeton API du panneau est requis.",
            ));
        }
        crate::security::url::validate_panel_url(base_url, allow_local)?;
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            token: token.to_string(),
            accept: accept.to_string(),
            allow_local,
        })
    }

    /// Resolve and pin a fresh approved address set for every operation.
    async fn secure_client(&self) -> Result<reqwest::Client> {
        let base = crate::security::url::validate_panel_url(&self.base_url, self.allow_local)?;
        let resolved = crate::security::url::resolve_allowed_addrs(&base, self.allow_local).await?;
        let host = base
            .host_str()
            .ok_or_else(|| app_error("invalid_url", "Hôte du panneau manquant."))?;
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(true)
            .resolve_to_addrs(host, &resolved)
            .build()
            .map_err(|_| app_error("api_client", "Client HTTP indisponible."))
    }

    /// Pterodactyl returns raw text rather than JSON for file contents.
    /// Keep authorization in Rust, and bound streamed responses.
    pub(crate) async fn fetch_text(&self, path: &str) -> Result<String> {
        let origin = panel_origin(&self.base_url, self.allow_local)?;
        check_panel_cooldown(&origin)?;
        let _permit = acquire_panel_request().await?;
        check_panel_cooldown(&origin)?;
        let client = self.secure_client().await?;
        check_panel_cooldown(&origin)?;
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let mut response = client
            .get(url)
            .headers(standard_panel_headers(&self.accept)?)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| app_error("api_network", "Impossible de joindre le panel."))?;
        record_panel_rate_limit(&origin, &response)?;
        if !response.status().is_success() {
            return Err(http_error(
                http_error_code(response.status()),
                "Le panel a refusé la lecture du fichier.",
            ));
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE_BYTES as u64)
        {
            return Err(app_error(
                "api_response_too_large",
                "Fichier trop volumineux.",
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| app_error("api_network", "Lecture de fichier impossible."))?
        {
            append_bounded_response_chunk(&mut bytes, &chunk)?;
        }
        String::from_utf8(bytes).map_err(|_| {
            app_error(
                "api_invalid_response",
                "Le fichier n'est pas du texte UTF-8.",
            )
        })
    }

    /// Pterodactyl expects raw text/plain rather than JSON for file writes.
    /// Credentials stay in the Rust provider, and DNS resolutions are pinned
    /// using the same validation as read-only API requests.
    pub(crate) async fn send_text(&self, path: &str, content: &str) -> Result<()> {
        if content.len() > crate::security::url::MAX_REQUEST_BODY_BYTES {
            return Err(app_error(
                "api_request_too_large",
                "Fichier trop volumineux.",
            ));
        }
        let origin = panel_origin(&self.base_url, self.allow_local)?;
        check_panel_cooldown(&origin)?;
        let _permit = acquire_panel_request().await?;
        check_panel_cooldown(&origin)?;
        let client = self.secure_client().await?;
        check_panel_cooldown(&origin)?;
        let mut headers = standard_panel_headers(&self.accept)?;
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            reqwest::header::HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let response = client
            .post(url)
            .headers(headers)
            .bearer_auth(&self.token)
            .body(content.to_owned())
            .send()
            .await
            .map_err(|_| app_error("api_network", "Impossible de joindre le panel."))?;
        record_panel_rate_limit(&origin, &response)?;
        if !response.status().is_success() {
            return Err(http_error(
                http_error_code(response.status()),
                "Le panel a refusé l'enregistrement du fichier.",
            ));
        }
        Ok(())
    }

    /// Centralized, sanitized telemetry for every Client API request.
    pub(crate) async fn send_json<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T> {
        let operation = api_operation(path, &self.accept);
        let method_label = method.as_str().to_owned();
        let started = Instant::now();
        let result = self
            .send_json_inner(method, path, body, operation, &method_label, started)
            .await;
        if let Err(error) = &result {
            // Responses from the panel are journaled in send_json_inner with
            // HTTP status and sanitized JSON. This records failures that occur
            // before an HTTP response exists (URL, DNS, TLS, timeout, size).
            if !matches!(
                error.code(),
                "api_auth_failed"
                    | "api_forbidden"
                    | "api_not_found"
                    | "api_validation_error"
                    | "api_rate_limited"
                    | "api_error"
                    | "api_invalid_response"
            ) {
                crate::diagnostics::record_api_exchange(
                    "warning",
                    operation,
                    error.code(),
                    "Requête API échouée avant réponse HTTP",
                    crate::diagnostics::ApiExchange {
                        method: &method_label,
                        status: None,
                        duration_ms: started.elapsed().as_millis().min(60_000) as u64,
                        content_type: None,
                        request: body,
                        response: None,
                    },
                );
            }
        }
        result
    }

    async fn send_json_inner<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
        operation: &'static str,
        method_label: &str,
        started: Instant,
    ) -> Result<T> {
        let origin = panel_origin(&self.base_url, self.allow_local)?;
        check_panel_cooldown(&origin)?;
        let _permit = acquire_panel_request().await?;
        check_panel_cooldown(&origin)?;
        let client = self.secure_client().await?;
        check_panel_cooldown(&origin)?;
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let mut builder = client
            .request(method, &url)
            .headers(standard_panel_headers(&self.accept)?);
        builder = builder.bearer_auth(&self.token);
        if let Some(b) = body {
            let payload = serde_json::to_vec(b)
                .map_err(|_| app_error("api_invalid_request", "Requête API invalide."))?;
            if payload.len() > crate::security::url::MAX_REQUEST_BODY_BYTES {
                return Err(app_error(
                    "api_request_too_large",
                    "Requête du panneau trop volumineuse.",
                ));
            }
            builder = builder.body(payload);
        }
        let mut response = builder
            .send()
            .await
            .map_err(|_| app_error("api_network", "Connexion au panneau refusée."))?;
        record_panel_rate_limit(&origin, &response)?;
        let status = response.status();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        // Apply the same bound to declared lengths and streamed chunks.
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(app_error(
                "api_response_too_large",
                "Réponse du panneau trop volumineuse.",
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| app_error("api_network", "Réponse du panneau illisible."))?
        {
            append_bounded_response_chunk(&mut bytes, &chunk)?;
        }
        let response_json = if status == reqwest::StatusCode::NO_CONTENT && bytes.is_empty() {
            Some(Value::Null)
        } else {
            serde_json::from_slice::<Value>(&bytes).ok()
        };
        let duration_ms = started.elapsed().as_millis().min(60_000) as u64;
        if !status.is_success() {
            let code = http_error_code(status);
            crate::diagnostics::record_api_exchange(
                "warning",
                operation,
                code,
                "Réponse HTTP en erreur",
                crate::diagnostics::ApiExchange {
                    method: method_label,
                    status: Some(status.as_u16()),
                    duration_ms,
                    content_type: content_type.as_deref(),
                    request: body,
                    response: response_json.as_ref(),
                },
            );
            let detail = parse_panel_error_detail(status, bytes.as_ref());
            return Err(http_error(code, detail));
        }
        let Some(response_json) = response_json else {
            crate::diagnostics::record_api_exchange(
                "warning",
                operation,
                "api_invalid_response",
                "Réponse HTTP non JSON",
                crate::diagnostics::ApiExchange {
                    method: method_label,
                    status: Some(status.as_u16()),
                    duration_ms,
                    content_type: content_type.as_deref(),
                    request: body,
                    response: None,
                },
            );
            return Err(app_error(
                "api_invalid_response",
                "Réponse de l'API du panneau illisible.",
            ));
        };
        match deserialize_success::<T>(status, bytes.as_ref()) {
            Ok(parsed) => {
                crate::diagnostics::record_api_exchange(
                    "info",
                    operation,
                    "api_ok",
                    "Réponse HTTP réussie",
                    crate::diagnostics::ApiExchange {
                        method: method_label,
                        status: Some(status.as_u16()),
                        duration_ms,
                        content_type: content_type.as_deref(),
                        request: body,
                        response: Some(&response_json),
                    },
                );
                Ok(parsed)
            }
            Err(_) => {
                crate::diagnostics::record_api_exchange(
                    "warning",
                    operation,
                    "api_invalid_response",
                    "JSON reçu mais incompatible avec le contrat",
                    crate::diagnostics::ApiExchange {
                        method: method_label,
                        status: Some(status.as_u16()),
                        duration_ms,
                        content_type: content_type.as_deref(),
                        request: body,
                        response: Some(&response_json),
                    },
                );
                Err(app_error(
                    "api_invalid_response",
                    "Réponse de l'API du panneau incompatible avec le format attendu.",
                ))
            }
        }
    }

    pub async fn get_account_wisp(&self) -> Result<Option<PanelUser>> {
        let response = self
            .send_json::<Value>(reqwest::Method::GET, "/api/client/auth/@me", None)
            .await?;
        parse_account_user(response)
    }

    pub async fn validate_wisp_token(&self) -> Result<PanelAccount> {
        let user = self.get_account_wisp().await?.ok_or_else(|| {
            app_error(
                "api_invalid_response",
                "Le panel a répondu sans compte WISP; tentative du format Pterodactyl Client API.",
            )
        })?;
        account_from_user(user)
    }

    pub async fn get_account_pterodactyl(&self) -> Result<Option<PanelUser>> {
        let response = self
            .send_json::<Value>(reqwest::Method::GET, "/api/client/account", None)
            .await?;
        parse_account_user(response)
    }

    pub async fn list_servers(&self, accept: &str, provider: &str) -> Result<Vec<PanelServer>> {
        const PAGE_SIZE: u64 = 25;
        const MAX_PAGES: u64 = 500;
        let client = ApiClient::new(&self.base_url, &self.token, accept, self.allow_local)?;
        let mut servers = Vec::new();
        for page in 1..=MAX_PAGES {
            let path = match provider {
                // Includes expose the address, node and software on compatible panels.
                "wisp" => format!(
                    "/api/client/servers?per_page={PAGE_SIZE}&page={page}&include=allocations,node,egg"
                ),
                "pterodactyl" => {
                    format!("/api/client?per_page={PAGE_SIZE}&page={page}&include=egg")
                }
                _ => return Err(app_error("api_config", "Fournisseur de panel inconnu.")),
            };
            let response = match client
                .send_json::<Value>(reqwest::Method::GET, &path, None)
                .await
            {
                Ok(response) => response,
                // Some WISP-compatible panels reject optional includes. Retry only a
                // read on a validation error; never retry authentication failures.
                Err(error) if provider == "wisp" && error.code() == "api_validation_error" => {
                    let baseline = format!("/api/client/servers?per_page={PAGE_SIZE}&page={page}");
                    client
                        .send_json::<Value>(reqwest::Method::GET, &baseline, None)
                        .await?
                }
                Err(error) => return Err(error),
            };
            let data = response
                .get("data")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    app_error(
                        "api_invalid_response",
                        "La liste des serveurs renvoyée par le panel est invalide.",
                    )
                })?;
            if data.is_empty() {
                break;
            }
            for server in data {
                servers.push(parse_server(server.clone())?);
            }
            let pagination: PaginationMeta = response
                .get("meta")
                .cloned()
                .and_then(|meta| serde_json::from_value(meta).ok())
                .unwrap_or_default();
            let has_next = pagination
                .pagination
                .links
                .next
                .as_ref()
                .is_some_and(|next| !next.is_empty());
            let total_pages = pagination.pagination.total_pages;
            let count = pagination.pagination.count;
            if (total_pages > 0 && page >= total_pages)
                || (total_pages == 0 && !has_next && count < PAGE_SIZE)
                || (total_pages == 0 && !has_next && data.len() < PAGE_SIZE as usize)
            {
                break;
            }
        }
        if servers.len() >= (MAX_PAGES * PAGE_SIZE) as usize {
            return Err(app_error(
                "api_pagination_limit",
                "Le panel contient trop de pages de serveurs pour une seule synchronisation.",
            ));
        }
        Ok(servers)
    }

    pub async fn get_server_resources(
        &self,
        accept: &str,
        server_identifier: &str,
    ) -> Result<PanelServerResources> {
        if server_identifier.is_empty()
            || !server_identifier.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '-' || character == '_'
            })
        {
            return Err(app_error(
                "api_invalid_request",
                "Identifiant de serveur invalide.",
            ));
        }
        let client = ApiClient::new(&self.base_url, &self.token, accept, self.allow_local)?;
        let response = client
            .send_json::<Value>(
                reqwest::Method::GET,
                &format!("/api/client/servers/{server_identifier}/resources"),
                None,
            )
            .await?;
        parse_server_resources(response)
    }

    pub async fn get_account(&self) -> Result<PanelAccount> {
        self.get_account_with_api()
            .await
            .map(|(account, _)| account)
    }

    pub async fn get_account_with_api(&self) -> Result<(PanelAccount, AccountApi)> {
        match self.get_account_wisp().await {
            Ok(Some(user)) => match account_from_user(user) {
                Ok(account) => Ok((account, AccountApi::Wisp)),
                Err(error) if fallback_to_pterodactyl(error.code()) => {
                    self.detect_pterodactyl_account().await
                }
                Err(error) => Err(error),
            },
            Ok(None) => self.detect_pterodactyl_account().await,
            Err(error) if fallback_to_pterodactyl(error.code()) => {
                self.detect_pterodactyl_account().await
            }
            Err(error) => Err(error),
        }
    }

    async fn detect_pterodactyl_account(&self) -> Result<(PanelAccount, AccountApi)> {
        let mut last_error = None;
        for (accept, version) in [
            (
                "application/vnd.pterodactyl.v1+json",
                AccountApi::PterodactylV1,
            ),
            ("application/json", AccountApi::PterodactylV2),
        ] {
            let client = ApiClient::new(&self.base_url, &self.token, accept, self.allow_local)?;
            match client.get_account_pterodactyl().await {
                Ok(Some(user)) => return account_from_user(user).map(|account| (account, version)),
                Ok(None) => {
                    last_error = Some(app_error(
                        "api_invalid_response",
                        "L’API Pterodactyl n’a pas renvoyé de compte utilisateur.",
                    ))
                }
                Err(error) if fallback_to_pterodactyl(error.code()) => last_error = Some(error),
                Err(error) => return Err(error),
            }
        }
        Err(last_error.unwrap_or_else(|| {
            app_error(
                "api_invalid_response",
                "Les API WISP et Pterodactyl n’ont pas renvoyé de compte utilisateur.",
            )
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_documented_json_headers_and_versioned_user_agent() {
        use reqwest::header::{ACCEPT, CONTENT_TYPE, USER_AGENT};
        for accept in [
            "application/vnd.wisp.v1+json",
            "application/vnd.wisp.v2+json",
            "application/vnd.pterodactyl.v1+json",
            "application/json",
        ] {
            let headers = super::standard_panel_headers(accept).unwrap();
            assert_eq!(headers.get(ACCEPT).unwrap(), accept);
            assert_eq!(headers.get(CONTENT_TYPE).unwrap(), "application/json");
            assert_eq!(
                headers.get(USER_AGENT).unwrap(),
                format!("HebergTonServ-Desktop/{}", env!("CARGO_PKG_VERSION")).as_str()
            );
            assert_eq!(headers.len(), 3);
        }
        assert!(super::standard_panel_headers("bad\naccept").is_err());
    }

    #[test]

    fn limits_streamed_responses_without_reading_the_entire_body() {
        let mut payload = vec![0u8; MAX_RESPONSE_BYTES - 1];
        append_bounded_response_chunk(&mut payload, &[1]).unwrap();
        let error = append_bounded_response_chunk(&mut payload, &[2]).unwrap_err();
        assert_eq!(error.code(), "api_response_too_large");
    }

    #[test]
    fn rejects_oversized_single_chunk_before_allocation() {
        let mut payload = Vec::new();
        let chunk = vec![0u8; MAX_RESPONSE_BYTES + 1];
        assert!(append_bounded_response_chunk(&mut payload, &chunk).is_err());
        assert!(payload.is_empty());
    }

    #[test]
    fn preserves_panel_error_messages_for_authentication_failures() {
        let error = parse_panel_error_detail(
            reqwest::StatusCode::UNAUTHORIZED,
            br#"{"message":"API token invalid"}"#,
        );
        assert_eq!(error, "API token invalid");
        assert_eq!(
            http_error_code(reqwest::StatusCode::UNAUTHORIZED),
            "api_auth_failed"
        );
    }

    #[test]
    fn preserves_pterodactyl_error_details_and_falls_back_on_invalid_json() {
        let detail = parse_panel_error_detail(
            reqwest::StatusCode::FORBIDDEN,
            br#"{"errors":[{"detail":"Permission denied"}]}"#,
        );
        assert_eq!(detail, "Permission denied");
        let fallback = parse_panel_error_detail(reqwest::StatusCode::FORBIDDEN, b"{broken");
        assert!(fallback.starts_with("Réponse HTTP 403"));
    }

    #[test]
    fn diagnostics_categorize_without_exposing_server_identifiers() {
        assert_eq!(
            api_operation(
                "/api/client/servers/private-identifier/websocket",
                "application/vnd.wisp.v1+json"
            ),
            "wisp_console_credentials"
        );
        assert_eq!(
            api_operation(
                "/api/client/servers/private-identifier/resources",
                "application/json"
            ),
            "pterodactyl_resources"
        );
        assert_eq!(
            api_operation("/api/client/account", "application/vnd.wisp.v1+json"),
            "wisp_account"
        );
    }

    #[test]
    fn rejects_missing_api_token_without_network_access() {
        let error = ApiClient::new("https://example.com", "   ", "application/json", false)
            .err()
            .expect("empty token must be rejected");
        assert_eq!(error.code(), "api_token");
    }

    #[test]
    fn rejects_insecure_panel_url_before_authentication() {
        let error = ApiClient::new(
            "http://example.com",
            "test-token",
            "application/json",
            false,
        )
        .err()
        .expect("HTTP URL must be rejected");
        assert_eq!(error.code(), "invalid_url");
    }

    #[test]
    fn never_retries_wisp_auth_failures_on_pterodactyl_api() {
        for status in [
            reqwest::StatusCode::UNAUTHORIZED,
            reqwest::StatusCode::FORBIDDEN,
            reqwest::StatusCode::TOO_MANY_REQUESTS,
        ] {
            assert!(!fallback_to_pterodactyl(http_error_code(status)));
        }
        assert_eq!(
            http_error_code(reqwest::StatusCode::UNAUTHORIZED),
            "api_auth_failed"
        );
        assert!(fallback_to_pterodactyl(http_error_code(
            reqwest::StatusCode::NOT_FOUND
        )));
        assert!(fallback_to_pterodactyl("api_invalid_response"));
        assert!(fallback_to_pterodactyl("api_error"));
        assert!(!fallback_to_pterodactyl("api_forbidden"));
        assert!(!fallback_to_pterodactyl("api_rate_limited"));
    }

    #[test]
    fn keeps_wisp_validation_errors_per_server_without_auth_fallback() {
        for status in [
            reqwest::StatusCode::BAD_REQUEST,
            reqwest::StatusCode::UNPROCESSABLE_ENTITY,
        ] {
            let code = http_error_code(status);
            assert_eq!(code, "api_validation_error");
            assert!(!fallback_to_pterodactyl(code));
        }
    }

    #[test]
    fn parses_documented_wisp_account_envelope_and_name_fields() {
        let value: Value = serde_json::from_str(
            r#"{"user":{"object":"user","attributes":{"id":3,"email":"client@example.test","name_first":"Ada","name_last":"Lovelace","root_admin":true}}}"#,
        ).unwrap();
        let user = parse_account_user(value).unwrap().unwrap();
        let account = account_from_user(user).unwrap();
        assert_eq!(account.id, 3);
        assert_eq!(account.email, "client@example.test");
        assert_eq!(account.display_name, "Ada Lovelace");
        assert!(account.admin);
    }

    #[test]
    fn parses_live_wisp_root_response_with_string_user_id() {
        let value: Value = serde_json::from_str(
            r#"{"object":"user","attributes":{"id":"user_test_12345","email":"client@example.test","name_first":"Ada","name_last":"Lovelace","root_admin":true,"has_servers":true}}"#,
        )
        .unwrap();
        let user = parse_account_user(value).unwrap().unwrap();
        let account = account_from_user(user).unwrap();
        assert_eq!(account.id, 0);
        assert_eq!(account.email, "client@example.test");
        assert_eq!(account.display_name, "Ada Lovelace");
        assert!(account.admin);
    }

    #[test]
    fn parses_wisp_and_pterodactyl_server_list_shapes() {
        let wisp = serde_json::json!({
            "uuid": "uuid-123", "uuidShort": "abc123", "name": "Serveur test",
            "description": "Description", "node": "game1", "egg": "Minecraft",
            "limits": {"memory": 4096, "disk": 8192, "cpu": 200, "databases": 2}
        });
        let parsed = parse_server(wisp).unwrap();
        assert_eq!(parsed.id, "uuid-123");
        assert_eq!(parsed.identifier, "abc123");
        assert_eq!(parsed.name, "Serveur test");
        assert_eq!(parsed.limits.memory, Some(4096));

        let pterodactyl = serde_json::json!({
            "attributes": {
                "uuid": "uuid-456", "identifier": "def456", "name": "Ptero",
                "node": "node-2", "egg": "FiveM", "limits": {"memory": 2048},
                "relationships": {"node": {"attributes": {"name": "node-2"}}}
            }
        });
        let parsed = parse_server(pterodactyl).unwrap();
        assert_eq!(parsed.identifier, "def456");
        assert_eq!(parsed.node.as_deref(), Some("node-2"));
    }

    #[test]
    fn parses_current_wisp_process_resource_shape() {
        let value = serde_json::json!({
            "status": "running",
            "process": {"cpu_used": 1.5, "memory_used": 48959488, "disk_used": 481333948,
                        "network": {"rx_bytes": 123, "tx_bytes": 456}}
        });
        let parsed = parse_server_resources(value).unwrap();
        assert_eq!(parsed.cpu_percent, Some(1.5));
        assert_eq!(parsed.memory_used_bytes, Some(48959488));
        assert_eq!(parsed.disk_used_bytes, Some(481333948));
        assert_eq!(parsed.network_rx_bytes, Some(123));
        assert_eq!(parsed.network_tx_bytes, Some(456));
    }

    #[test]
    fn wisp_allocation_primary_is_selected() {
        let server = serde_json::json!({
            "uuid": "uuid-123", "uuid_short": "abcd1234", "name": "server",
            "relationships": {"allocations": {"data": [
                {"attributes": {"primary": false, "ip": "192.0.2.1", "port": 1111}},
                {"attributes": {"primary": true, "ip": "192.0.2.2", "port": 2222}}
            ]}}
        });
        assert_eq!(
            parse_server(server).unwrap().connect_address.as_deref(),
            Some("192.0.2.2:2222")
        );
    }

    #[test]
    fn extracts_egg_thumbnail_from_wisp_and_pterodactyl_relationships() {
        let server = serde_json::json!({
            "object": "server",
            "attributes": {
                "uuid": "server-123",
                "uuid_short": "abcdef01",
                "name": "FiveM",
                "relationships": {
                    "egg": {"data": {"object": "egg", "attributes": {
                        "name": "FiveM & RedM",
                        "thumbnail": {"url": "/storage/eggs/fivem.webp"},
                        "docker_images": {"main": "ghcr.io/pterodactyl/yolks:nodejs"}
                    }}}
                }
            }
        });
        let parsed = parse_server(server).unwrap();
        assert_eq!(
            parsed.thumbnail_url.as_deref(),
            Some("/storage/eggs/fivem.webp")
        );
        assert_eq!(parsed.egg.as_deref(), Some("FiveM & RedM"));

        let docker = serde_json::json!({
            "uuid": "server-456",
            "name": "NodeJS",
            "image": "ghcr.io/pterodactyl/yolks:nodejs"
        });
        assert!(parse_server(docker).unwrap().thumbnail_url.is_none());
        let direct = serde_json::json!({
            "uuid": "server-789", "name": "Minecraft",
            "thumbnail_url": "https://cdn.example.com/game.webp"
        });
        assert_eq!(
            parse_server(direct).unwrap().thumbnail_url.as_deref(),
            Some("https://cdn.example.com/game.webp")
        );
    }

    #[test]
    fn reads_wisp_pagination_metadata() {
        let value = serde_json::json!({
            "meta": {"pagination": {"total_pages": 4, "current_page": 2, "count": 25, "links": {"next": "?page=3"}}}
        });
        let meta: PaginationMeta = serde_json::from_value(value["meta"].clone()).unwrap();
        assert_eq!(meta.pagination.total_pages, 4);
        assert_eq!(meta.pagination.current_page, 2);
        assert!(meta.pagination.links.next.is_some());
    }

    #[test]
    fn parses_pterodactyl_v2_root_user_response_without_wisp_envelope() {
        let value: Value = serde_json::from_str(
            r#"{"object":"user","attributes":{"id":22065,"admin":false,"username":"skye_42","email":"skye@example.test","first_name":"Skye","last_name":"Rogahn","language":"en"}}"#,
        ).unwrap();
        let user = parse_account_user(value).unwrap().unwrap();
        let account = account_from_user(user).unwrap();
        assert_eq!(account.id, 22065);
        assert_eq!(account.username, "skye_42");
        assert_eq!(account.display_name, "Skye Rogahn");
        assert!(!account.admin);
    }

    #[test]
    fn empty_wisp_user_envelope_is_a_fallback_case() {
        let value: Value = serde_json::from_str(r#"{"user":null}"#).unwrap();
        assert!(parse_account_user(value).unwrap().is_none());
        assert!(fallback_to_pterodactyl("api_invalid_response"));
    }

    #[test]
    fn accepts_empty_204_body_for_delete_responses() {
        let response: serde_json::Value = deserialize_success(reqwest::StatusCode::NO_CONTENT, b"")
            .expect("HTTP 204 is valid for successful deletion");
        assert!(response.is_null());
    }

    #[test]
    fn does_not_hide_invalid_json_in_successful_struct_responses() {
        let parsed = deserialize_success::<PanelListResponse<serde_json::Value>>(
            reqwest::StatusCode::OK,
            b"{not-valid-json",
        );
        assert!(parsed.is_err());
        assert_eq!(parsed.err().unwrap().code(), "api_invalid_response");
    }

    #[test]
    fn parses_wisp_documented_status_proc_limits_network_and_query() {
        let payload = serde_json::json!({
            "status": 1,
            "proc": {
                "memory": {"total": 1_821_257_728u64, "limit": 2_048_000_000u64},
                "cpu": {"total": 53.81, "limit": 200},
                "disk": {"used": 102_577_308u64, "limit": 5000},
                "network": {"eth0": {"rx_bytes": 6517, "tx_bytes": 6703}}
            },
            "query": {"players": [{}, {}], "maxplayers": 20, "connect": "game.example.test:25565"}
        });
        let resources = parse_server_resources(payload).unwrap();
        assert_eq!(resources.state.as_deref(), Some("running"));
        assert_eq!(resources.memory_used_bytes, Some(1_821_257_728));
        assert_eq!(resources.memory_limit_bytes, Some(2_048_000_000));
        assert_eq!(resources.cpu_percent, Some(53.81));
        assert_eq!(resources.cpu_limit_percent, Some(200.0));
        assert_eq!(resources.disk_used_bytes, Some(102_577_308));
        assert_eq!(resources.disk_limit_bytes, Some(5000 * 1024 * 1024));
        assert_eq!(resources.network_rx_bytes, Some(6517));
        assert_eq!(resources.network_tx_bytes, Some(6703));
        assert_eq!(resources.players, Some(2));
        assert_eq!(resources.max_players, Some(20));
        assert_eq!(
            resources.connect_address.as_deref(),
            Some("game.example.test:25565")
        );
    }

    #[test]
    fn parses_wisp_offline_and_nested_query_player_counts() {
        let offline = parse_server_resources(serde_json::json!({"status": 0})).unwrap();
        assert_eq!(offline.state.as_deref(), Some("offline"));
        let online = parse_server_resources(serde_json::json!({
            "status": "1",
            "query": {"raw": {"gamespy": {
                "raw": {"numplayers": "4"}, "maxplayers": 64
            }}}
        }))
        .unwrap();
        assert_eq!(online.state.as_deref(), Some("running"));
        assert_eq!(online.players, Some(4));
        assert_eq!(online.max_players, Some(64));
    }

    #[test]
    fn parses_pterodactyl_documented_stats_envelope() {
        let resources = parse_server_resources(serde_json::json!({
            "object": "stats",
            "attributes": {
                "current_state": "running",
                "is_suspended": false,
                "resources": {
                    "memory_bytes": 588_701_696,
                    "cpu_absolute": 12.5,
                    "disk_bytes": 130_156_361,
                    "network_rx_bytes": 694_220,
                    "network_tx_bytes": 337_090
                }
            }
        }))
        .unwrap();
        assert_eq!(resources.state.as_deref(), Some("running"));
        assert_eq!(resources.memory_used_bytes, Some(588_701_696));
        assert_eq!(resources.cpu_percent, Some(12.5));
        assert_eq!(resources.disk_used_bytes, Some(130_156_361));
        assert_eq!(resources.network_rx_bytes, Some(694_220));
        assert_eq!(resources.network_tx_bytes, Some(337_090));
        assert_eq!(resources.players, None);
    }

    #[test]
    fn rejects_successful_unrecognized_resource_shapes_instead_of_faking_offline() {
        let error = parse_server_resources(serde_json::json!({"data": []})).unwrap_err();
        assert_eq!(error.code(), "api_invalid_response");
        let error = parse_server_resources(serde_json::json!({})).unwrap_err();
        assert_eq!(error.code(), "api_invalid_response");
    }

    #[test]
    fn parses_numeric_server_status_to_support_wisp_list_status() {
        let s = parse_server(serde_json::json!({
            "attributes": {"uuid": "abcd-1234", "uuid_short": "abcd1234",
                "name": "Local test", "status": 1}
        }))
        .unwrap();
        assert_eq!(s.status.as_deref(), Some("1"));
    }
}

#[cfg(test)]
mod cooldown_tests {
    use super::*;

    #[test]
    fn retry_after_handles_seconds_dates_and_bad_headers() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-09T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(retry_after_delay(Some("42"), now), Duration::from_secs(42));
        assert_eq!(
            retry_after_delay(Some("Wed, 09 Dec 2026 12:00:30 GMT"), now),
            Duration::from_secs(30)
        );
        assert_eq!(
            retry_after_delay(Some("Wed, 09 Dec 2026 11:59:00 GMT"), now),
            Duration::from_secs(1)
        );
        assert_eq!(
            retry_after_delay(Some("99999999999999999999999999"), now),
            Duration::from_secs(300)
        );
        assert_eq!(
            retry_after_delay(Some("invalid"), now),
            Duration::from_secs(5)
        );
        assert_eq!(retry_after_delay(None, now), Duration::from_secs(5));
    }

    #[test]
    fn cooldown_is_per_origin_and_cannot_be_shortened() {
        let now = Instant::now();
        let mut state = PanelCooldowns::default();
        state.record("https://one.example", now, Duration::from_secs(30));
        state.record("https://one.example", now, Duration::from_secs(2));
        assert_eq!(
            state.remaining("https://one.example", now),
            Some(Duration::from_secs(30))
        );
        assert_eq!(state.remaining("https://two.example", now), None);
        assert_eq!(
            state.remaining("https://one.example", now + Duration::from_secs(31)),
            None
        );
        assert_eq!(
            panel_origin("https://ONE.example:443/path", false).unwrap(),
            "https://one.example"
        );
    }

    #[test]
    fn active_cooldowns_are_bounded_without_evicting_active_entries() {
        let now = Instant::now();
        let mut state = PanelCooldowns::default();
        for index in 0..MAX_COOLDOWN_ORIGINS {
            state.record(
                &format!("https://panel{index}.example"),
                now,
                Duration::from_secs(20),
            );
        }
        state.record("https://overflow.example", now, Duration::from_secs(30));
        assert_eq!(state.deadlines.len(), MAX_COOLDOWN_ORIGINS);
        assert_eq!(
            state.remaining("https://other.example", now),
            Some(Duration::from_secs(30))
        );
        assert_eq!(
            state.remaining("https://panel0.example", now + Duration::from_secs(31)),
            None
        );
        assert!(state.deadlines.is_empty());
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod live_tests;
