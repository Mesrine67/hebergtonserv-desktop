//! Manual, ignored live contract checks. No Tauri command, no production code.
use super::*;
use std::io::{self, BufRead};
use zeroize::Zeroizing;

const FIELDS: &[&str] = &[
    "object",
    "data",
    "attributes",
    "meta",
    "pagination",
    "relationships",
    "id",
    "uuid",
    "identifier",
    "name",
    "username",
    "email",
    "user",
    "current_page",
    "total_pages",
    "per_page",
    "count",
    "total",
    "links",
    "next",
    "previous",
    "resources",
    "cpu_absolute",
    "memory_bytes",
    "disk_bytes",
    "uptime",
    "uptime_ms",
    "current_state",
    "state",
    "is_suspended",
    "allocations",
    "ip",
    "port",
    "is_default",
    "created_at",
    "completed_at",
    "is_successful",
    "is_locked",
    "bytes",
    "database",
    "host",
    "permissions",
    "status",
    "cpu",
    "memory",
    "disk",
    "network",
];

// Fixed vocabulary only. Never copy a response string, arbitrary object key,
// array contents beyond the first sample, identifier, or response body.
fn shape(value: &Value, depth: usize) -> Value {
    match value {
        Value::Object(object) if depth > 0 => {
            let fields: serde_json::Map<String, Value> = FIELDS
                .iter()
                .filter_map(|&key| {
                    object
                        .get(key)
                        .map(|v| (key.to_owned(), shape(v, depth - 1)))
                })
                .collect();
            serde_json::json!({"type":"object","fields":fields})
        }
        Value::Array(items) if depth > 0 => serde_json::json!({
            "type":"array", "first": items.first().map(|value| shape(value, depth - 1))
        }),
        Value::Object(_) => Value::String("object".into()),
        Value::Array(_) => Value::String("array".into()),
        Value::Null => Value::String("null".into()),
        Value::Bool(_) => Value::String("boolean".into()),
        Value::Number(_) => Value::String("number".into()),
        Value::String(_) => Value::String("string".into()),
    }
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

struct Target {
    label: &'static str,
    path: String,
    required: bool,
}

fn targets(provider: &str, version: &str, identifier: &str) -> Option<(&'static str, Vec<Target>)> {
    if !valid_identifier(identifier) {
        return None;
    }
    let (accept, account, servers, users, database) = match (provider, version) {
        ("wisp", "v1") => (
            "application/vnd.wisp.v1+json",
            "/api/client/auth/@me",
            "/api/client/servers?page=1&per_page=5",
            "subusers?page=1&per_page=5",
            "databases?include=host",
        ),
        ("pterodactyl", "v1") => (
            "application/vnd.pterodactyl.v1+json",
            "/api/client/account",
            "/api/client?page=1&per_page=5",
            "users",
            "databases",
        ),
        ("pterodactyl", "v2") => (
            "application/json",
            "/api/client/account",
            "/api/client?page=1&per_page=5",
            "users",
            "databases",
        ),
        _ => return None,
    };
    let mut list = vec![
        Target {
            label: "account",
            path: account.into(),
            required: true,
        },
        Target {
            label: "servers",
            path: servers.into(),
            required: true,
        },
    ];
    for (label, suffix) in [
        ("resources", "resources"),
        ("subusers", users),
        ("databases", database),
    ] {
        list.push(Target {
            label,
            path: format!("/api/client/servers/{identifier}/{suffix}"),
            required: false,
        });
    }
    if provider == "pterodactyl" {
        for (label, suffix) in [
            ("backups", "backups?page=1"),
            ("allocations", "network/allocations"),
        ] {
            list.push(Target {
                label,
                path: format!("/api/client/servers/{identifier}/{suffix}"),
                required: false,
            });
        }
    }
    Some((accept, list))
}

async fn inspect(client: &ApiClient, target: &Target) -> Result<(reqwest::StatusCode, bool)> {
    let origin = panel_origin(&client.base_url, false)?;
    check_panel_cooldown(&origin)?;
    let _permit = acquire_panel_request().await?;
    check_panel_cooldown(&origin)?;
    let transport = client.secure_client().await?;
    check_panel_cooldown(&origin)?;
    let started = Instant::now();
    let mut response = transport
        .get(format!(
            "{}{}",
            client.base_url.trim_end_matches('/'),
            target.path
        ))
        .headers(standard_panel_headers(&client.accept)?)
        .bearer_auth(&client.token)
        .send()
        .await
        .map_err(|_| app_error("api_network", "Live request failed."))?;
    let status = response.status();
    record_panel_rate_limit(&origin, &response)?;
    // No raw MIME values, headers, response error details, or response logging.
    let json_mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| {
            v.trim().eq_ignore_ascii_case("application/json")
                || v.trim().to_ascii_lowercase().ends_with("+json")
        });
    let mut schema = None;
    if status.is_success() && json_mime {
        let mut bytes = Zeroizing::new(Vec::new());
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| app_error("api_network", "Live response failed."))?
        {
            append_bounded_response_chunk(&mut bytes, &chunk)?;
        }
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            schema = Some(shape(&value, 5));
        }
    }
    println!(
        "{}",
        serde_json::json!({
            "endpoint": target.label, "status": status.as_u16(),
            "duration_ms": started.elapsed().as_millis().min(60_000) as u64,
            "json_mime": json_mime, "shape": schema,
        })
    );
    Ok((status, schema.is_some()))
}

#[tokio::test]
#[ignore = "Manual read-only test on an authorized isolated panel; never run in CI"]
async fn panel_live_contracts() {
    assert!(
        !["CI", "GITHUB_ACTIONS", "RUNNER_NAME"]
            .iter()
            .any(|name| std::env::var_os(name).is_some()),
        "Live checks are disabled in CI."
    );
    // Input supplied only by the manual launcher. No command-line key or .env.
    let mut lines = io::stdin().lock().lines();
    let provider = lines
        .next()
        .and_then(|v| v.ok())
        .expect("Provider missing.");
    let version = lines
        .next()
        .and_then(|v| v.ok())
        .expect("API version missing.");
    let base_url = lines
        .next()
        .and_then(|v| v.ok())
        .expect("Panel URL missing.");
    let identifier = lines
        .next()
        .and_then(|v| v.ok())
        .expect("Server identifier missing.");
    let token = Zeroizing::new(
        lines
            .next()
            .and_then(|v| v.ok())
            .expect("Client key missing."),
    );
    drop(lines);
    assert!(
        !token.trim().is_empty() && token.len() <= 4096,
        "Invalid client key."
    );
    let (accept, list) =
        targets(&provider, &version, &identifier).expect("Invalid provider, version or server.");
    let mut client = ApiClient::new(&base_url, &token, accept, false)
        .unwrap_or_else(|_| panic!("Invalid panel configuration."));
    let mut complete = true;
    for target in &list {
        match inspect(&client, target).await {
            Ok((status, valid)) => {
                if matches!(status.as_u16(), 401 | 403 | 429)
                    || (target.required && (!status.is_success() || !valid))
                {
                    complete = false;
                    break;
                }
            }
            Err(_) => {
                println!(
                    "{}",
                    serde_json::json!({"endpoint":target.label,"result":"transport_or_response_error"})
                );
                complete = false;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // Existing API client retains an owned copy; clear it before leaving.
    use zeroize::Zeroize;
    client.token.zeroize();
    assert!(
        complete,
        "Live checks stopped: inspect the sanitized results."
    );
}

#[test]
fn live_shape_never_copies_arbitrary_keys_or_values() {
    let input = serde_json::json!({"secret-key-value":"private", "data":[{"attributes":{"email":"private@example.test","id":"private-id","token":"secret","cpu_absolute":42,"other":{"secret":"private"}}}]});
    let projected = shape(&input, 5).to_string();
    assert!(projected.contains("cpu_absolute"));
    assert!(projected.contains("number"));
    for secret in ["secret-key-value", "private", "token", "42", "other"] {
        assert!(!projected.contains(secret));
    }
}

#[test]
fn live_targets_are_closed_and_provider_specific() {
    let (mime, wisp) = targets("wisp", "v1", "fixture-server").unwrap();
    assert_eq!(mime, "application/vnd.wisp.v1+json");
    assert_eq!(wisp.len(), 5);
    assert!(!wisp.iter().any(|target| target.path.contains("backups")));
    let (_, ptero) = targets("pterodactyl", "v2", "fixture-server").unwrap();
    assert_eq!(ptero.len(), 7);
    assert!(targets("wisp", "v2", "fixture-server").is_none());
    assert!(targets("wisp", "v1", "../other").is_none());
    assert!(targets("other", "v1", "fixture-server").is_none());
}
