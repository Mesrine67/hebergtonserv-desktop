use crate::AppState;
use crate::errors::{Result, app_error};
use crate::providers::http::{AccountApi, ApiClient};
use crate::providers::pterodactyl::PterodactylProvider;
use crate::providers::wisp::WispProvider;
use crate::providers::{PanelProvider, ProviderKind};
use crate::security::{console_scope, url};
use crate::storage::Storage;
use crate::storage::models::{PanelConfig, PanelsDocument};
use keyring::Entry;
use serde::Serialize;
use zeroize::Zeroizing;

#[derive(Debug, Clone, Serialize)]
pub struct PanelCheckResult {
    pub panel_id: String,
    pub status: String,
    pub message: String,
    pub provider: String,
    pub account_label: Option<String>,
    pub api_keys_supported: bool,
    pub ssh_keys_supported: bool,
}

fn panel_credential_service() -> &'static str {
    // A Preview must never read, overwrite or delete panel API credentials
    // belonging to the user's stable installation.
    if env!("CARGO_PKG_VERSION").contains('-') {
        "hebergtonserv-desktop.preview.panel"
    } else {
        "hebergtonserv-desktop.panel"
    }
}

fn credential_entry(panel_id: &str) -> Result<Entry> {
    Entry::new(panel_credential_service(), panel_id).map_err(|_| {
        app_error(
            "panel_keyring",
            "Le coffre de secrets Windows est indisponible.",
        )
    })
}

fn read_optional_credential(entry: &Entry) -> Result<Option<Zeroizing<String>>> {
    match entry.get_password() {
        Ok(value) => Ok(Some(Zeroizing::new(value))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(app_error(
            "panel_keyring",
            "Impossible de lire le coffre d'identifiants Windows.",
        )),
    }
}

fn write_optional_credential(entry: &Entry, value: Option<&str>) -> Result<()> {
    let result = match value {
        Some(value) => entry.set_password(value),
        None => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            result => result,
        },
    };
    result.map_err(|_| {
        app_error(
            "panel_keyring",
            "Impossible de modifier le coffre d'identifiants Windows.",
        )
    })
}

// Compensate a successful side effect if the following durable commit fails.
// No secret or backend error details are included in the reconciliation error.
fn commit_with_rollback<T>(
    apply: impl FnOnce() -> Result<()>,
    commit: impl FnOnce() -> Result<T>,
    rollback: impl FnOnce() -> Result<()>,
) -> Result<T> {
    apply()?;
    match commit() {
        Ok(value) => Ok(value),
        Err(error) => {
            rollback().map_err(|_| {
                app_error(
                    "panel_reconcile_required",
                    "Le stockage et le coffre n'ont pas pu être réconciliés. Vérifiez le jeton du panneau.",
                )
            })?;
            Err(error)
        }
    }
}

// Must be called under the storage lock. A process crash between the two
// stores cannot be made atomic by this compensation mechanism.
fn credential_and_commit<T>(
    entry: &Entry,
    value: Option<&str>,
    commit: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let previous = read_optional_credential(entry)?;
    commit_with_rollback(
        || write_optional_credential(entry, value),
        commit,
        || write_optional_credential(entry, previous.as_ref().map(|value| value.as_str())),
    )
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct WispLoginResult {
    pub panel_id: String,
    pub display_name: String,
    pub email: String,
    pub provider: String,
}

#[tauri::command]
pub async fn login_wisp(
    state: tauri::State<'_, AppState>,
    base_url: String,
    token: String,
) -> Result<WispLoginResult> {
    if token.trim().is_empty() || token.len() > 4096 {
        return Err(app_error("api_token", "Jeton API vide ou trop long."));
    }
    let base = url::validate_panel_url(&base_url, false)?;
    url::verify_resolved_host(&base, false).await?;
    let client = ApiClient::new(
        base.as_str(),
        token.trim(),
        "application/vnd.wisp.v1+json",
        false,
    )?;
    let (account, detected_api) = client.get_account_with_api().await?;
    let provider_name = match detected_api {
        AccountApi::Wisp => "wisp",
        AccountApi::PterodactylV1 | AccountApi::PterodactylV2 => "pterodactyl",
    };
    let detected_version = match detected_api {
        AccountApi::Wisp => "auto",
        AccountApi::PterodactylV1 => "1",
        AccountApi::PterodactylV2 => "2",
    };
    let panel_id = Storage::with_write_lock(|| {
        let mut document =
            Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
        let panel_id = document
            .data
            .panels
            .iter()
            .find(|panel| {
                panel.base_url.trim_end_matches('/') == base.as_str().trim_end_matches('/')
            })
            .map(|panel| panel.id.clone())
            .unwrap_or_else(|| format!("{provider_name}-{}", uuid::Uuid::new_v4()));
        let name = if base
            .host_str()
            .is_some_and(|host| host.eq_ignore_ascii_case("manage.hebergtonserv.com"))
        {
            "HébergTonServ".to_string()
        } else {
            base.host_str().unwrap_or("WISP").to_string()
        };
        let panel = PanelConfig {
            id: panel_id.clone(),
            name,
            provider: provider_name.to_string(),
            base_url: base.as_str().trim_end_matches('/').to_string(),
            pterodactyl_version: detected_version.to_string(),
            allow_local: false,
            status: Some("ok".to_string()),
            account_label: Some(account.display_name.clone()),
            last_checked_at: Some(chrono::Utc::now().to_rfc3339()),
        };
        if let Some(existing) = document
            .data
            .panels
            .iter_mut()
            .find(|panel| panel.id == panel_id)
        {
            *existing = panel;
        } else {
            document.data.panels.push(panel);
        }
        let entry = credential_entry(&panel_id)?;
        credential_and_commit(&entry, Some(token.trim()), || {
            Storage::write_json_unlocked(&state.storage.panels_path, &document, 1)?;
            Ok(panel_id)
        })
    })?;
    Ok(WispLoginResult {
        panel_id,
        display_name: account.display_name,
        email: account.email,
        provider: provider_name.to_string(),
    })
}

fn provider_for(panel: &PanelConfig) -> Result<Box<dyn PanelProvider>> {
    let base_url = panel.base_url.clone();
    let token = credential_entry(&panel.id)?.get_password().map_err(|_| {
        app_error(
            "api_token",
            "Configurez le jeton API du panneau dans les paramètres.",
        )
    })?;
    if token.trim().is_empty() {
        return Err(app_error("api_token", "Le jeton API du panneau est vide."));
    }
    let allow_local = panel.allow_local;
    let version = panel.pterodactyl_version.clone();
    if panel.provider == ProviderKind::Pterodactyl.as_str() {
        Ok(Box::new(PterodactylProvider::new(
            &base_url,
            &token,
            allow_local,
            &version,
        )))
    } else {
        Ok(Box::new(WispProvider::new(
            &base_url,
            &token,
            allow_local,
            &version,
        )))
    }
}

#[tauri::command]
pub async fn list_panels(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<PanelConfig>> {
    let scope = console_scope::for_window(window.label())?;
    let mut document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    if let Some(scope) = scope {
        document
            .data
            .panels
            .retain(|panel| panel.id == scope.panel_id);
    }
    Ok(document.data.panels)
}

#[tauri::command]
pub async fn save_panel(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    panel: PanelConfig,
) -> Result<()> {
    Storage::update_json(
        &state.storage.panels_path,
        PanelsDocument::default(),
        1,
        |document| {
            if let Some(existing) = document
                .data
                .panels
                .iter_mut()
                .find(|existing| existing.id == panel.id)
            {
                *existing = panel;
            } else {
                document.data.panels.push(panel);
            }
            Ok(())
        },
    )
}

#[tauri::command]
pub async fn set_panel_token(
    state: tauri::State<'_, AppState>,
    id: String,
    token: String,
) -> Result<()> {
    if token.trim().is_empty() || token.len() > 4096 {
        return Err(app_error("api_token", "Jeton API vide ou trop long."));
    }
    Storage::with_write_lock(|| {
        let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
        if !document.data.panels.iter().any(|panel| panel.id == id) {
            return Err(app_error("panel_not_found", "Panneau introuvable."));
        }
        let entry = credential_entry(&id)?;
        write_optional_credential(&entry, Some(token.trim()))
    })
}

#[tauri::command]
pub async fn panel_token_configured(state: tauri::State<'_, AppState>, id: String) -> Result<bool> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    if !document.data.panels.iter().any(|p| p.id == id) {
        return Err(app_error("panel_not_found", "Panneau introuvable."));
    }
    Ok(credential_entry(&id)?
        .get_password()
        .map(|s| !s.is_empty())
        .unwrap_or(false))
}

#[tauri::command]
pub async fn delete_panel(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<()> {
    Storage::with_write_lock(|| {
        let mut document =
            Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
        document.data.panels.retain(|panel| panel.id != id);
        let entry = credential_entry(&id)?;
        credential_and_commit(&entry, None, || {
            Storage::write_json_unlocked(&state.storage.panels_path, &document, 1)
        })
    })
}

#[tauri::command]
pub async fn create_panel_api_key(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    panel_id: String,
    description: String,
    allowed_ips: Vec<String>,
) -> Result<crate::providers::models::CreatedPanelApiKey> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|p| p.id == panel_id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let provider = provider_for(&panel)?;
    let result = provider.create_api_key(&description, &allowed_ips).await?;
    if !result.supported {
        return Err(app_error(
            "not_supported",
            result
                .message
                .unwrap_or_else(|| "Non supporté.".to_string()),
        ));
    }
    result
        .value
        .ok_or_else(|| app_error("api_error", "Réponse invalide."))
}

#[tauri::command]
pub async fn create_panel_ssh_key(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    panel_id: String,
    name: String,
    public_key: String,
) -> Result<crate::providers::models::PanelSshKey> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|p| p.id == panel_id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let provider = provider_for(&panel)?;
    let result = provider.create_ssh_key(&name, &public_key).await?;
    if !result.supported {
        return Err(app_error(
            "not_supported",
            result
                .message
                .unwrap_or_else(|| "Non supporté.".to_string()),
        ));
    }
    result
        .value
        .ok_or_else(|| app_error("api_error", "Réponse invalide."))
}

#[tauri::command]
pub async fn revoke_panel_api_key(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    panel_id: String,
    identifier: String,
) -> Result<()> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|p| p.id == panel_id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let provider = provider_for(&panel)?;
    let result = provider.revoke_api_key(&identifier).await?;
    if !result.supported {
        return Err(app_error(
            "not_supported",
            result
                .message
                .unwrap_or_else(|| "Non supporté.".to_string()),
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn delete_panel_ssh_key(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    panel_id: String,
    fingerprint: String,
) -> Result<()> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|p| p.id == panel_id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let provider = provider_for(&panel)?;
    let result = provider.delete_ssh_key(&fingerprint).await?;
    if !result.supported {
        return Err(app_error(
            "not_supported",
            result
                .message
                .unwrap_or_else(|| "Non supporté.".to_string()),
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn check_panel(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<PanelCheckResult> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let url = url::validate_panel_url(&panel.base_url, panel.allow_local)?;
    url::verify_resolved_host(&url, panel.allow_local).await?;
    let token = credential_entry(&panel.id)?.get_password().map_err(|_| {
        app_error(
            "api_token",
            "Configurez le jeton API du panneau dans les paramètres.",
        )
    })?;
    let detection_accept =
        if panel.provider == "wisp" && panel.pterodactyl_version == "wisp-v2-experimental" {
            "application/vnd.wisp.v2+json"
        } else {
            "application/vnd.wisp.v1+json"
        };
    let detected = ApiClient::new(&panel.base_url, &token, detection_accept, panel.allow_local)?
        .get_account_with_api()
        .await?
        .1;
    let (detected_provider, detected_version) = match detected {
        AccountApi::Wisp => (ProviderKind::Wisp.as_str(), "auto"),
        AccountApi::PterodactylV1 => (ProviderKind::Pterodactyl.as_str(), "1"),
        AccountApi::PterodactylV2 => (ProviderKind::Pterodactyl.as_str(), "2"),
    };
    let mut effective_panel = panel.clone();
    effective_panel.provider = detected_provider.to_string();
    effective_panel.pterodactyl_version = detected_version.to_string();
    let provider = provider_for(&effective_panel)?;
    let account = provider.account().await?;
    // Key-management endpoints are optional in WISP-compatible panels. An
    // unsupported or incompatible payload must not invalidate a verified
    // Client API identity and server access.
    let api_keys = provider.list_api_keys().await;
    let ssh_keys = provider.list_ssh_keys().await;
    let result = PanelCheckResult {
        panel_id: panel.id.clone(),
        status: "ok".to_string(),
        message: format!("Compte vérifié : {}", account.display_name),
        provider: detected_provider.to_string(),
        account_label: Some(account.display_name.clone()),
        api_keys_supported: api_keys.is_ok_and(|capability| capability.supported),
        ssh_keys_supported: ssh_keys.is_ok_and(|capability| capability.supported),
    };
    Storage::update_json(
        &state.storage.panels_path,
        PanelsDocument::default(),
        1,
        |updated| {
            let existing = updated
                .data
                .panels
                .iter_mut()
                .find(|entry| entry.id == id)
                .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
            if existing.base_url != panel.base_url
                || existing.provider != panel.provider
                || existing.pterodactyl_version != panel.pterodactyl_version
                || existing.allow_local != panel.allow_local
            {
                return Err(app_error(
                    "panel_changed",
                    "Le panneau a changé pendant la vérification.",
                ));
            }
            existing.status = Some(result.status.clone());
            existing.provider = detected_provider.to_string();
            existing.pterodactyl_version = detected_version.to_string();
            existing.account_label = result.account_label.clone();
            existing.last_checked_at = Some(chrono::Utc::now().to_rfc3339());
            Ok(())
        },
    )?;
    Ok(result)
}

#[derive(Debug, Clone, Serialize)]
pub struct PanelAccountSummary {
    pub panel_id: String,
    pub provider: String,
    pub base_url: String,
    pub account: crate::providers::models::PanelAccount,
}

#[tauri::command]
pub async fn get_panel_account(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<PanelAccountSummary> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let account = provider_for(&panel)?.account().await?;
    Ok(PanelAccountSummary {
        panel_id: panel.id,
        provider: panel.provider,
        base_url: panel.base_url,
        account,
    })
}

#[tauri::command]
pub async fn list_panel_servers(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<Vec<crate::providers::models::PanelServer>> {
    let scope = console_scope::require_panel(window.label(), &id)?;
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let result = provider_for(&panel)?
        .list_servers()
        .await
        .map(|mut servers| {
            if let Some(scope) = scope {
                servers.retain(|server| {
                    server.identifier == scope.identifier && server.id == scope.server_id
                });
            }
            servers
        });
    match &result {
        Ok(servers) => crate::diagnostics::record(
            "info",
            "panel_servers",
            "list_ok",
            if servers.is_empty() {
                "Liste de serveurs vide"
            } else {
                "Liste de serveurs reçue"
            },
        ),
        Err(error) => crate::diagnostics::record(
            "error",
            "panel_servers",
            error.code(),
            "Impossible de lister les serveurs",
        ),
    }
    result
}

/// Thumbnail URLs come from untrusted panel metadata. Validate both an optional
/// CDN host and relative panel paths before any network request, with no
/// redirects or credential forwarding to third-party hosts.
fn thumbnail_target(
    base: &::url::Url,
    raw: &str,
    allow_local_panel: bool,
) -> Result<(::url::Url, bool)> {
    if raw.is_empty() || raw.len() > 2048 {
        return Err(app_error("image_url_invalid", "Image de service invalide."));
    }
    let target = base
        .join(raw)
        .map_err(|_| app_error("image_url_invalid", "Image de service invalide."))?;
    if target.scheme() != "https"
        || target.username() != ""
        || target.password().is_some()
        || target.fragment().is_some()
    {
        return Err(app_error(
            "image_url_invalid",
            "Seules les images HTTPS sont acceptées.",
        ));
    }
    let same_origin = target.origin() == base.origin();
    // An explicit local-panel exemption cannot be used for arbitrary CDN hosts.
    let allow_local = same_origin && allow_local_panel;
    let mut validated = target.clone();
    validated.set_query(None);
    url::validate_panel_url(validated.as_str(), allow_local)?;
    Ok((target, same_origin))
}

#[tauri::command]
pub async fn get_panel_thumbnail(
    state: tauri::State<'_, AppState>,
    id: String,
    thumbnail_url: String,
) -> Result<String> {
    use base64::Engine as _;

    const MAX_THUMBNAIL_BYTES: usize = 768 * 1024;
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let base = url::validate_panel_url(&panel.base_url, panel.allow_local)?;
    let (target, same_origin) = thumbnail_target(&base, &thumbnail_url, panel.allow_local)?;
    let allowed_local = same_origin && panel.allow_local;
    let resolved = url::resolve_allowed_addrs(&target, allowed_local).await?;
    let host = target
        .host_str()
        .ok_or_else(|| app_error("image_url_invalid", "Hôte de l'image invalide."))?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(12))
        .connect_timeout(std::time::Duration::from_secs(5))
        .resolve_to_addrs(host, &resolved)
        .build()
        .map_err(|_| app_error("image_unavailable", "Client d'image indisponible."))?;
    let mut request = client.get(target);
    if same_origin {
        // Never forward the bearer token to a remote CDN or other origin.
        if let Ok(token) = credential_entry(&panel.id).and_then(|key| {
            key.get_password()
                .map_err(|_| app_error("panel_keyring", "Accès au panel indisponible."))
        }) {
            request = request.bearer_auth(token);
        }
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| app_error("image_unavailable", "Image de service inaccessible."))?;
    if !response.status().is_success() {
        return Err(app_error(
            "image_unavailable",
            "Image de service indisponible.",
        ));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        content_type.as_str(),
        "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/avif"
    ) {
        return Err(app_error(
            "image_type_invalid",
            "Format d'image non autorisé.",
        ));
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_THUMBNAIL_BYTES as u64)
    {
        return Err(app_error(
            "image_too_large",
            "Image de service trop volumineuse.",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| app_error("image_unavailable", "Lecture de l'image impossible."))?
    {
        if chunk.len() > MAX_THUMBNAIL_BYTES.saturating_sub(bytes.len()) {
            return Err(app_error(
                "image_too_large",
                "Image de service trop volumineuse.",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err(app_error("image_unavailable", "Image de service vide."));
    }
    Ok(format!(
        "data:{content_type};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[cfg(test)]
mod panel_credential_isolation_tests {
    use super::panel_credential_service;

    #[test]
    fn preview_cannot_reuse_stable_panel_credentials() {
        if env!("CARGO_PKG_VERSION").contains('-') {
            assert_eq!(
                panel_credential_service(),
                "hebergtonserv-desktop.preview.panel"
            );
        } else {
            assert_eq!(panel_credential_service(), "hebergtonserv-desktop.panel");
        }
    }
}

#[cfg(test)]
mod panel_thumbnail_url_tests {
    use super::thumbnail_target;

    #[test]
    fn accepts_relative_panel_image_and_public_cdn_without_leaking_origin() {
        let base = ::url::Url::parse("https://manage.example.com/").unwrap();
        let (local, same) = thumbnail_target(&base, "/storage/eggs/100.webp", false).unwrap();
        assert_eq!(
            local.as_str(),
            "https://manage.example.com/storage/eggs/100.webp"
        );
        assert!(same);
        let (_, same) =
            thumbnail_target(&base, "https://images.example.net/fivem.png?ver=2", false).unwrap();
        assert!(!same);
    }

    #[test]
    fn rejects_unsafe_thumbnail_schemes_and_embedded_credentials() {
        let base = ::url::Url::parse("https://manage.example.com/").unwrap();
        for raw in [
            "http://example.net/foo.png",
            "file:///etc/passwd",
            "data:image/png;base64,AA==",
            "https://user:password@example.net/image.webp",
            "https://images.example.net/image.webp#part",
        ] {
            assert!(thumbnail_target(&base, raw, false).is_err(), "{raw}");
        }
    }
}

#[tauri::command]
pub async fn list_panel_server_subusers(
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
) -> Result<crate::providers::Capability<Vec<crate::providers::models::PanelSubuser>>> {
    if identifier.is_empty()
        || identifier.len() > 128
        || !identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(app_error("api_config", "Identifiant serveur invalide."));
    }
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let url = url::validate_panel_url(&panel.base_url, panel.allow_local)?;
    url::verify_resolved_host(&url, panel.allow_local).await?;
    provider_for(&panel)?
        .list_server_subusers(&identifier)
        .await
}

fn validate_server_path(identifier: &str, path: &str) -> Result<()> {
    if identifier.is_empty()
        || identifier.len() > 128
        || !identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || path.len() > 2048
        || !path.starts_with('/')
        || path.contains('\\')
        || path.split('/').any(|part| part == "..")
    {
        return Err(app_error(
            "api_invalid_request",
            "Chemin ou identifiant serveur invalide.",
        ));
    }
    Ok(())
}

async fn server_provider(
    state: &tauri::State<'_, AppState>,
    id: &str,
) -> Result<Box<dyn PanelProvider>> {
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    provider_for(&panel)
}

#[tauri::command]
pub async fn list_panel_server_files(
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
    path: String,
) -> Result<Vec<crate::providers::models::PanelFileEntry>> {
    validate_server_path(&identifier, &path)?;
    server_provider(&state, &id)
        .await?
        .list_server_files(&identifier, &path)
        .await
}

#[tauri::command]
pub async fn read_panel_server_file(
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
    path: String,
) -> Result<String> {
    validate_server_path(&identifier, &path)?;
    server_provider(&state, &id)
        .await?
        .read_server_file(&identifier, &path)
        .await
}

#[tauri::command]
pub async fn write_panel_server_file(
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
    path: String,
    content: String,
) -> Result<()> {
    validate_server_path(&identifier, &path)?;
    // Enforce a bound before attempting to build a JSON or text/plain request.
    if content.len() > crate::security::url::MAX_REQUEST_BODY_BYTES / 2 {
        return Err(app_error(
            "api_request_too_large",
            "Fichier trop volumineux pour l'éditeur intégré.",
        ));
    }
    server_provider(&state, &id)
        .await?
        .write_server_file(&identifier, &path, &content)
        .await
}

#[tauri::command]
pub async fn list_panel_server_databases(
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
) -> Result<Vec<crate::providers::models::PanelDatabase>> {
    if identifier.is_empty()
        || identifier.len() > 128
        || !identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(app_error(
            "api_invalid_request",
            "Identifiant serveur invalide.",
        ));
    }
    server_provider(&state, &id)
        .await?
        .list_server_databases(&identifier)
        .await
}

#[tauri::command]
pub async fn list_panel_server_backups(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
    page: u32,
) -> Result<crate::providers::Capability<crate::providers::models::PanelBackupPage>> {
    if window.label() != "main" {
        return Err(app_error(
            "console_scope",
            "Cette opération est réservée à la fenêtre principale.",
        ));
    }
    crate::providers::inventory::backup_path(&identifier, page)?;
    server_provider(&state, &id)
        .await?
        .list_server_backups(&identifier, page)
        .await
}

#[tauri::command]
pub async fn list_panel_server_allocations(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
) -> Result<crate::providers::Capability<Vec<crate::providers::models::PanelAllocation>>> {
    if window.label() != "main" {
        return Err(app_error(
            "console_scope",
            "Cette opération est réservée à la fenêtre principale.",
        ));
    }
    crate::providers::inventory::allocation_path(&identifier)?;
    server_provider(&state, &id)
        .await?
        .list_server_allocations(&identifier)
        .await
}

#[tauri::command]
pub async fn get_panel_server_resources(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
) -> Result<crate::providers::models::PanelServerResources> {
    let scope = console_scope::require_panel(window.label(), &id)?;
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    console_scope::require_api_identifier(scope.as_ref(), &panel, &identifier)?;
    let result = provider_for(&panel)?.server_resources(&identifier).await;
    if let Err(error) = &result {
        crate::diagnostics::record(
            "warning",
            "panel_resources",
            error.code(),
            "Ressources indisponibles",
        );
    }
    result
}

#[tauri::command]
pub async fn send_panel_server_power_signal(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
    signal: String,
) -> Result<()> {
    let scope = console_scope::require_panel(window.label(), &id)?;
    if !matches!(signal.as_str(), "start" | "restart" | "stop" | "kill") {
        return Err(app_error("api_invalid_request", "Action serveur invalide."));
    }
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    console_scope::require_api_identifier(scope.as_ref(), panel, &identifier)?;
    provider_for(panel)?
        .send_server_power_signal(&identifier, &signal)
        .await?;
    Ok(())
}

/// Normalize only the two documented response keys; never log the URL or token.
fn console_socket_url(data: &serde_json::Value) -> Option<&str> {
    data.get("socket")
        .or_else(|| data.get("url"))
        .and_then(serde_json::Value::as_str)
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsoleCredentials {
    pub socket: String,
    pub token: String,
}

/// Ephemeral Wings credentials: never persist, print, cache or send to diagnostics.
#[tauri::command]
pub async fn get_panel_console_credentials(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
) -> Result<ConsoleCredentials> {
    let scope = console_scope::require_panel(window.label(), &id)?;
    let result = get_panel_console_credentials_inner(state, id, identifier, scope.as_ref()).await;
    match &result {
        Ok(_) => crate::diagnostics::record(
            "info",
            "console_credentials",
            "credentials_ok",
            "Accès à la console autorisé",
        ),
        Err(error) => crate::diagnostics::record(
            "error",
            "console_credentials",
            error.code(),
            "Accès à la console impossible",
        ),
    }
    result
}

async fn get_panel_console_credentials_inner(
    state: tauri::State<'_, AppState>,
    id: String,
    identifier: String,
    scope: Option<&console_scope::ConsoleScope<'_>>,
) -> Result<ConsoleCredentials> {
    if identifier.is_empty()
        || identifier.len() > 128
        || !identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(app_error(
            "api_invalid_request",
            "Identifiant serveur invalide.",
        ));
    }
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    console_scope::require_api_identifier(scope, panel, &identifier)?;
    let token = credential_entry(&panel.id)?
        .get_password()
        .map_err(|_| app_error("api_token", "Clé Client API indisponible."))?;
    let accept = if panel.provider == "wisp" {
        if panel.pterodactyl_version == "wisp-v2-experimental" {
            "application/vnd.wisp.v2+json"
        } else {
            "application/vnd.wisp.v1+json"
        }
    } else {
        "application/json"
    };
    let client = ApiClient::new(&panel.base_url, &token, accept, panel.allow_local)?;
    let response: serde_json::Value = client
        .send_json(
            reqwest::Method::GET,
            &format!("/api/client/servers/{identifier}/websocket"),
            None,
        )
        .await?;
    let data = response.get("data").unwrap_or(&response);
    // WISP legacy returns {url, token}; Pterodactyl uses {data:{socket, token}}.
    // Both endpoint shapes are read-only; the resulting URL is validated below.
    let socket = console_socket_url(data)
        .ok_or_else(|| app_error("api_invalid_response", "Adresse WebSocket manquante."))?;
    let ephemeral = data
        .get("token")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| app_error("api_invalid_response", "Jeton WebSocket manquant."))?;
    let socket_url = reqwest::Url::parse(socket)
        .map_err(|_| app_error("api_invalid_response", "Adresse WebSocket invalide."))?;
    if socket_url.scheme() != "wss"
        || socket_url.host_str().is_none()
        || !socket_url.username().is_empty()
        || socket_url.password().is_some()
        || socket_url.query().is_some()
        || ephemeral.len() > 8192
        || ephemeral.is_empty()
    {
        return Err(app_error(
            "api_invalid_response",
            "WebSocket Wings non sécurisé ou jeton invalide.",
        ));
    }
    // Reject private/loopback Wings targets before opening a native WebSocket.
    let mut probe = socket_url.clone();
    probe
        .set_scheme("https")
        .map_err(|_| app_error("api_invalid_response", "Adresse WebSocket invalide."))?;
    crate::security::url::verify_resolved_host(&probe, panel.allow_local).await?;
    Ok(ConsoleCredentials {
        socket: socket.to_string(),
        token: ephemeral.to_string(),
    })
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ResourceRequest {
    pub key: String,
    pub identifier: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResourceResult {
    pub key: String,
    pub resources: Option<crate::providers::models::PanelServerResources>,
    pub error_code: Option<String>,
}

fn resource_batch_plan(requests: &[ResourceRequest]) -> Result<Vec<String>> {
    use std::collections::HashSet;
    let mut keys = HashSet::new();
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    if requests.len() > 16 {
        return Err(app_error(
            "api_invalid_request",
            "Liste de ressources invalide.",
        ));
    }
    for item in requests {
        if item.key.is_empty()
            || item.key.len() > 128
            || !keys.insert(item.key.as_str())
            || item.identifier.is_empty()
            || item.identifier.len() > 128
            || !item
                .identifier
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            return Err(app_error(
                "api_invalid_request",
                "Liste de ressources invalide.",
            ));
        }
        if seen.insert(item.identifier.as_str()) {
            unique.push(item.identifier.clone());
        }
    }
    Ok(unique)
}

fn expand_resource_results(
    requests: Vec<ResourceRequest>,
    fetched: &std::collections::HashMap<String, ResourceResult>,
) -> Vec<ResourceResult> {
    requests
        .into_iter()
        .map(|request| {
            let result = fetched.get(&request.identifier);
            ResourceResult {
                key: request.key,
                resources: result.and_then(|item| item.resources.clone()),
                error_code: result.map_or_else(
                    || Some("task_failed".into()),
                    |item| item.error_code.clone(),
                ),
            }
        })
        .collect()
}

/// Fetch up to one page of resources in groups of four. Avoid the previous
/// 12-request burst, which could trigger rate limits or stall weaker panels.
#[tauri::command]
pub async fn get_panel_resources_batch(
    state: tauri::State<'_, AppState>,
    id: String,
    requests: Vec<ResourceRequest>,
) -> Result<Vec<ResourceResult>> {
    let unique = resource_batch_plan(&requests)?;
    let document = Storage::read_json(&state.storage.panels_path, PanelsDocument::default())?;
    let panel = document
        .data
        .panels
        .iter()
        .find(|panel| panel.id == id)
        .cloned()
        .ok_or_else(|| app_error("panel_not_found", "Panneau introuvable."))?;
    let mut fetched = std::collections::HashMap::with_capacity(unique.len());
    for chunk in unique.chunks(4) {
        // Keep identifiers outside the tasks so a failed join still has a
        // corresponding error result. Dropping JoinSet aborts remaining jobs.
        let mut jobs = tokio::task::JoinSet::new();
        let mut pending = std::collections::HashMap::new();
        for identifier in chunk {
            let panel = panel.clone();
            let request_id = identifier.clone();
            let handle = jobs.spawn(async move {
                match provider_for(&panel) {
                    Ok(provider) => provider.server_resources(&request_id).await,
                    Err(error) => Err(error),
                }
            });
            pending.insert(handle.id(), identifier.clone());
        }
        while let Some(joined) = jobs.join_next_with_id().await {
            let (task_id, resources, error_code) = match joined {
                Ok((task_id, Ok(resources))) => (task_id, Some(resources), None),
                Ok((task_id, Err(error))) => (task_id, None, Some(error.code().to_string())),
                Err(error) => (error.id(), None, Some("task_failed".to_string())),
            };
            if let Some(identifier) = pending.remove(&task_id) {
                if let Some(code) = &error_code {
                    crate::diagnostics::record(
                        "warning",
                        "panel_resources",
                        code,
                        "Échec du chargement de ressources",
                    );
                }
                fetched.insert(
                    identifier.clone(),
                    ResourceResult {
                        key: identifier,
                        resources,
                        error_code,
                    },
                );
            }
        }
    }
    let results = expand_resource_results(requests, &fetched);
    let failures = results
        .iter()
        .filter(|result| result.error_code.is_some())
        .count();
    crate::diagnostics::record_batch_summary(results.len(), failures);
    if failures == 0 {
        crate::diagnostics::record(
            "info",
            "panel_resources",
            "batch_ok",
            "Lecture des ressources terminée",
        );
    } else {
        crate::diagnostics::record(
            "warning",
            "panel_resources",
            "batch_partial",
            "Certaines ressources sont indisponibles",
        );
    }
    Ok(results)
}

#[cfg(test)]
mod console_credentials_tests {
    use super::*;

    #[test]
    fn accepts_wisp_url_and_pterodactyl_socket_responses() {
        let wisp = serde_json::json!({"url": "wss://node.example.test/ws", "token": "test"});
        let pterodactyl =
            serde_json::json!({"data": {"socket": "wss://node.example.test/ws", "token": "test"}});
        assert_eq!(
            console_socket_url(&wisp),
            Some("wss://node.example.test/ws")
        );
        assert_eq!(
            console_socket_url(&pterodactyl["data"]),
            Some("wss://node.example.test/ws")
        );
        assert_eq!(
            console_socket_url(&serde_json::json!({"token": "test"})),
            None
        );
    }
}

#[cfg(test)]
mod credential_transaction_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn commit_failure_restores_previous_credential() {
        let state = Cell::new(1);
        let result: Result<()> = commit_with_rollback(
            || {
                state.set(2);
                Ok(())
            },
            || Err(app_error("test_write", "Synthetic storage failure")),
            || {
                state.set(1);
                Ok(())
            },
        );
        assert_eq!(state.get(), 1);
        assert_eq!(result.unwrap_err().code(), "test_write");
    }

    #[test]
    fn rollback_failure_is_explicit() {
        let result: Result<()> = commit_with_rollback(
            || Ok(()),
            || Err(app_error("test_write", "Synthetic storage failure")),
            || Err(app_error("test_restore", "Synthetic credential failure")),
        );
        assert_eq!(result.unwrap_err().code(), "panel_reconcile_required");
    }

    #[test]
    fn successful_commit_does_not_restore_and_failed_apply_does_not_commit() {
        let state = Cell::new(0);
        let result = commit_with_rollback(
            || {
                state.set(1);
                Ok(())
            },
            || Ok(42),
            || {
                state.set(2);
                Ok(())
            },
        );
        assert_eq!(result.unwrap(), 42);
        assert_eq!(state.get(), 1);
        let failed: Result<()> = commit_with_rollback(
            || Err(app_error("test_apply", "Synthetic credential failure")),
            || {
                state.set(3);
                Ok(())
            },
            || {
                state.set(4);
                Ok(())
            },
        );
        assert_eq!(failed.unwrap_err().code(), "test_apply");
        assert_eq!(state.get(), 1);
    }
}

#[cfg(test)]
mod resource_batch_tests {
    use super::*;
    use std::collections::HashMap;

    fn request(key: &str, identifier: &str) -> ResourceRequest {
        ResourceRequest {
            key: key.into(),
            identifier: identifier.into(),
        }
    }

    #[test]
    fn deduplicates_identifiers_in_first_seen_order() {
        let plan =
            resource_batch_plan(&[request("a", "s1"), request("b", "s2"), request("c", "s1")])
                .unwrap();
        assert_eq!(plan, ["s1", "s2"]);
    }

    #[test]
    fn rejects_duplicate_keys_invalid_identifiers_and_large_batches() {
        assert!(resource_batch_plan(&[request("a", "s1"), request("a", "s2")]).is_err());
        assert!(resource_batch_plan(&[request("a", "../s")]).is_err());
        assert!(resource_batch_plan(&[request("", "s1")]).is_err());
        let requests: Vec<_> = (0..17).map(|i| request(&i.to_string(), "s1")).collect();
        assert!(resource_batch_plan(&requests).is_err());
        assert!(resource_batch_plan(&[]).unwrap().is_empty());
    }

    #[test]
    fn expands_partial_results_and_missing_tasks_in_input_order() {
        let fetched = HashMap::from([
            (
                "s1".into(),
                ResourceResult {
                    key: "s1".into(),
                    resources: Some(crate::providers::models::PanelServerResources::default()),
                    error_code: None,
                },
            ),
            (
                "s2".into(),
                ResourceResult {
                    key: "s2".into(),
                    resources: None,
                    error_code: Some("api_forbidden".into()),
                },
            ),
        ]);
        let result = expand_resource_results(
            vec![
                request("a", "s1"),
                request("b", "s2"),
                request("c", "s1"),
                request("d", "s3"),
            ],
            &fetched,
        );
        assert_eq!(
            result
                .iter()
                .map(|item| item.key.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
        assert!(result[0].resources.is_some());
        assert_eq!(result[1].error_code.as_deref(), Some("api_forbidden"));
        assert!(result[2].resources.is_some());
        assert_eq!(result[3].error_code.as_deref(), Some("task_failed"));
    }
}
