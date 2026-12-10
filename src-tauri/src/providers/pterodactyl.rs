use crate::errors::Result;
use crate::providers::http::ApiClient;
use crate::providers::models::{
    CreatedPanelApiKey, PanelAccount, PanelAllocation, PanelApiKey, PanelBackupPage, PanelDatabase,
    PanelFileEntry, PanelServerResources, PanelSshKey, PanelSubuser,
};
use crate::providers::{Capability, PanelProvider, ProviderKind};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub struct PterodactylProvider {
    pub base_url: String,
    pub token: String,
    pub allow_local: bool,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyListResponse {
    #[serde(default)]
    pub data: Vec<PanelApiKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyCreateResponse {
    #[serde(default)]
    pub object: Option<String>,
    #[serde(default)]
    pub attributes: PanelApiKey,
    #[serde(default)]
    pub meta: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SshKeyListResponse {
    #[serde(default)]
    pub data: Vec<PanelSshKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubuserListResponse {
    #[serde(default)]
    pub data: Vec<SubuserResource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubuserResource {
    pub attributes: PanelSubuser,
}

impl PterodactylProvider {
    pub fn new(base_url: &str, token: &str, allow_local: bool, version: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            token: token.to_string(),
            allow_local,
            version: version.to_string(),
        }
    }

    fn accept(&self) -> &'static str {
        // Pterodactyl 2.x documents application/json. Legacy and auto stay
        // on the existing v1 media type for backward compatibility.
        if matches!(self.version.as_str(), "2" | "2.0" | "v2") {
            "application/json"
        } else {
            "application/vnd.pterodactyl.v1+json"
        }
    }

    fn help_url(&self, page: &str) -> String {
        format!("{}/{}", self.base_url.trim_end_matches('/'), page)
    }
}

#[async_trait]
impl PanelProvider for PterodactylProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Pterodactyl
    }

    async fn account(&self) -> Result<PanelAccount> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        client.get_account_pterodactyl().await.map(|user| {
            let attributes = user.map(|user| user.attributes).unwrap_or_default();
            let display_name = if attributes.first_name.is_some() || attributes.last_name.is_some()
            {
                format!(
                    "{}{}",
                    attributes.first_name.as_deref().unwrap_or(""),
                    attributes.last_name.as_deref().unwrap_or("")
                )
            } else {
                attributes.username.clone().unwrap_or_default()
            };
            PanelAccount {
                id: attributes.id.unwrap_or(0),
                username: attributes.username.clone().unwrap_or_default(),
                email: attributes.email.clone().unwrap_or_default(),
                display_name,
                admin: attributes.root_admin.unwrap_or(false) || attributes.admin.unwrap_or(false),
            }
        })
    }

    async fn list_servers(&self) -> Result<Vec<crate::providers::models::PanelServer>> {
        ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?
            .list_servers(self.accept(), "pterodactyl")
            .await
    }

    async fn server_resources(&self, identifier: &str) -> Result<PanelServerResources> {
        ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?
            .get_server_resources(self.accept(), identifier)
            .await
    }

    async fn send_server_power_signal(&self, identifier: &str, signal: &str) -> Result<()> {
        if !identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || identifier.is_empty()
            || identifier.len() > 128
            || !matches!(signal, "start" | "restart" | "stop" | "kill")
        {
            return Err(crate::errors::app_error(
                "api_invalid_request",
                "Action serveur invalide.",
            ));
        }
        ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?
            .send_json::<serde_json::Value>(
                reqwest::Method::POST,
                &format!("/api/client/servers/{identifier}/power"),
                Some(&serde_json::json!({ "signal": signal })),
            )
            .await?;
        Ok(())
    }

    async fn list_server_files(&self, identifier: &str, path: &str) -> Result<Vec<PanelFileEntry>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("directory", path)
            .finish();
        let response = client
            .send_json::<Value>(
                reqwest::Method::GET,
                &format!("/api/client/servers/{identifier}/files/list?{query}"),
                None,
            )
            .await?;
        let rows = response
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                crate::errors::app_error(
                    "api_invalid_response",
                    "Liste de fichiers Pterodactyl invalide.",
                )
            })?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                let attrs = row.get("attributes").unwrap_or(row);
                let name = attrs.get("name")?.as_str()?.to_string();
                let kind = if attrs.get("is_file").and_then(Value::as_bool) == Some(false) {
                    "directory"
                } else {
                    "file"
                }
                .to_string();
                let child_path = if path == "/" {
                    format!("/{name}")
                } else {
                    format!("{}/{name}", path.trim_end_matches('/'))
                };
                Some(PanelFileEntry {
                    name,
                    path: child_path,
                    kind,
                    size: attrs.get("size").and_then(Value::as_u64),
                    modified_at: attrs
                        .get("modified_at")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                })
            })
            .collect())
    }

    async fn read_server_file(&self, identifier: &str, path: &str) -> Result<String> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("file", path)
            .finish();
        client
            .fetch_text(&format!(
                "/api/client/servers/{identifier}/files/contents?{query}"
            ))
            .await
    }

    async fn write_server_file(&self, identifier: &str, path: &str, content: &str) -> Result<()> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("file", path)
            .finish();
        client
            .send_text(
                &format!("/api/client/servers/{identifier}/files/write?{query}"),
                content,
            )
            .await
    }

    async fn list_server_databases(&self, identifier: &str) -> Result<Vec<PanelDatabase>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let response = client
            .send_json::<Value>(
                reqwest::Method::GET,
                &format!("/api/client/servers/{identifier}/databases"),
                None,
            )
            .await?;
        let rows = response
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                crate::errors::app_error(
                    "api_invalid_response",
                    "Liste de bases Pterodactyl invalide.",
                )
            })?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                let attrs = row.get("attributes").unwrap_or(row);
                let id = attrs
                    .get("id")?
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| attrs.get("id")?.as_u64().map(|v| v.to_string()))?;
                Some(PanelDatabase {
                    id,
                    name: attrs.get("name")?.as_str()?.to_string(),
                    username: attrs
                        .get("username")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    password: None,
                    host: attrs.get("host").and_then(|v| {
                        v.get("address")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| v.as_str().map(str::to_string))
                    }),
                    connections_from: attrs
                        .get("connections_from")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    jdbc_connection_string: None,
                    phpmyadmin_url: None,
                })
            })
            .collect())
    }

    async fn list_api_keys(&self) -> Result<Capability<Vec<PanelApiKey>>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let result = client
            .send_json::<ApiKeyListResponse>(
                reqwest::Method::GET,
                "/api/client/account/api-keys",
                None,
            )
            .await;
        match result {
            Ok(response) => Ok(Capability::supported(response.data)),
            Err(error) => {
                if error.code() == "api_not_found" {
                    return Ok(Capability::unsupported(
                        "L'endpoint de gestion des clés API n'est pas exposé par cette instance.",
                        Some(self.help_url("account/api-keys")),
                        false,
                    ));
                }
                Err(error)
            }
        }
    }

    async fn create_api_key(
        &self,
        description: &str,
        allowed_ips: &[String],
    ) -> Result<Capability<CreatedPanelApiKey>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let mut body = serde_json::json!({ "description": description });
        if !allowed_ips.is_empty() {
            body["allowed_ips"] = serde_json::json!(allowed_ips);
        }
        let result = client
            .send_json::<ApiKeyCreateResponse>(
                reqwest::Method::POST,
                "/api/client/account/api-keys",
                Some(&body),
            )
            .await;
        match result {
            Ok(response) => Ok(Capability::supported(CreatedPanelApiKey {
                key: response.attributes,
                secret_token: response.meta.and_then(|meta| {
                    meta.get("secret_token")
                        .and_then(|value| value.as_str())
                        .map(|value| value.to_string())
                }),
            })),
            Err(error) => {
                if error.code() == "api_not_found" {
                    return Ok(Capability::unsupported(
                        "La création de clés API n'est pas exposée par cette instance.",
                        Some(self.help_url("account/api-keys")),
                        false,
                    ));
                }
                Err(error)
            }
        }
    }

    async fn revoke_api_key(&self, identifier: &str) -> Result<Capability<()>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let result = client
            .send_json::<serde_json::Value>(
                reqwest::Method::DELETE,
                &format!("/api/client/account/api-keys/{identifier}"),
                None,
            )
            .await;
        match result {
            Ok(_) => Ok(Capability::supported(())),
            Err(error) => {
                if error.code() == "api_not_found" {
                    return Ok(Capability::unsupported(
                        "La révocation de clés API n'est pas exposée par cette instance.",
                        Some(self.help_url("account/api-keys")),
                        false,
                    ));
                }
                Err(error)
            }
        }
    }

    async fn list_ssh_keys(&self) -> Result<Capability<Vec<PanelSshKey>>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let result = client
            .send_json::<SshKeyListResponse>(
                reqwest::Method::GET,
                "/api/client/account/ssh-keys",
                None,
            )
            .await;
        match result {
            Ok(response) => Ok(Capability::supported(response.data)),
            Err(error) => {
                if error.code() == "api_not_found" {
                    return Ok(Capability::unsupported(
                        "La gestion des clés SSH n'est pas exposée par cette instance.",
                        Some(self.help_url("account/ssh-keys")),
                        false,
                    ));
                }
                Err(error)
            }
        }
    }

    async fn create_ssh_key(
        &self,
        name: &str,
        public_key: &str,
    ) -> Result<Capability<PanelSshKey>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let body = serde_json::json!({ "name": name, "public_key": public_key });
        let result = client
            .send_json::<PanelSshKey>(
                reqwest::Method::POST,
                "/api/client/account/ssh-keys",
                Some(&body),
            )
            .await;
        match result {
            Ok(response) => Ok(Capability::supported(response)),
            Err(error) => {
                if error.code() == "api_not_found" {
                    return Ok(Capability::unsupported(
                        "La création de clés SSH n'est pas exposée par cette instance.",
                        Some(self.help_url("account/ssh-keys")),
                        false,
                    ));
                }
                Err(error)
            }
        }
    }

    async fn delete_ssh_key(&self, fingerprint: &str) -> Result<Capability<()>> {
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let body = serde_json::json!({ "fingerprint": fingerprint });
        let result = client
            .send_json::<serde_json::Value>(
                reqwest::Method::POST,
                "/api/client/account/ssh-keys/remove",
                Some(&body),
            )
            .await;
        match result {
            Ok(_) => Ok(Capability::supported(())),
            Err(error) => {
                if error.code() == "api_not_found" {
                    return Ok(Capability::unsupported(
                        "La révocation de clés SSH n'est pas exposée par cette instance.",
                        Some(self.help_url("account/ssh-keys")),
                        false,
                    ));
                }
                Err(error)
            }
        }
    }

    async fn list_server_backups(
        &self,
        identifier: &str,
        page: u32,
    ) -> Result<Capability<PanelBackupPage>> {
        let path = crate::providers::inventory::backup_path(identifier, page)?;
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let value = client
            .send_json::<Value>(reqwest::Method::GET, &path, None)
            .await?;
        Ok(Capability::supported(
            crate::providers::inventory::parse_backups(value, page)?,
        ))
    }

    async fn list_server_allocations(
        &self,
        identifier: &str,
    ) -> Result<Capability<Vec<PanelAllocation>>> {
        let path = crate::providers::inventory::allocation_path(identifier)?;
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let value = client
            .send_json::<Value>(reqwest::Method::GET, &path, None)
            .await?;
        Ok(Capability::supported(
            crate::providers::inventory::parse_allocations(value)?,
        ))
    }

    async fn list_server_subusers(
        &self,
        identifier: &str,
    ) -> Result<Capability<Vec<PanelSubuser>>> {
        if identifier.is_empty()
            || identifier.len() > 128
            || !identifier
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(crate::errors::app_error(
                "api_config",
                "Identifiant serveur invalide.",
            ));
        }
        let client = ApiClient::new(&self.base_url, &self.token, self.accept(), self.allow_local)?;
        let result = client
            .send_json::<SubuserListResponse>(
                reqwest::Method::GET,
                &format!("/api/client/servers/{identifier}/users"),
                None,
            )
            .await;
        match result {
            Ok(response) => Ok(Capability::supported(
                response
                    .data
                    .into_iter()
                    .map(|item| item.attributes)
                    .collect(),
            )),
            Err(error) if error.code() == "api_not_found" => Ok(Capability::unsupported(
                "La gestion des sous-utilisateurs n’est pas exposée par cette version du panel.",
                Some(self.help_url("")),
                false,
            )),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod compatibility_tests {
    use super::PterodactylProvider;

    #[test]
    fn pterodactyl_v2_uses_json_without_changing_legacy_profiles() {
        for version in ["2", "2.0", "v2"] {
            assert_eq!(
                PterodactylProvider::new("https://panel.example.test", "token", false, version)
                    .accept(),
                "application/json"
            );
        }
        for version in ["auto", "1", "1.x"] {
            assert_eq!(
                PterodactylProvider::new("https://panel.example.test", "token", false, version)
                    .accept(),
                "application/vnd.pterodactyl.v1+json"
            );
        }
    }

    #[test]
    fn parses_documented_subuser_response_with_permissions() {
        let response: super::SubuserListResponse = serde_json::from_value(serde_json::json!({
            "object": "list",
            "data": [{"object": "server_subuser", "attributes": {
                "uuid": "user-uuid", "identifier": "user_123", "username": "tester",
                "email": "tester@example.test", "2fa_enabled": false,
                "created_at": "2026-11-03T00:00:00Z", "permissions": ["websocket.connect", "control.console"]
            }}]
        })).unwrap();
        let user = response.data.into_iter().next().unwrap().attributes;
        assert_eq!(user.uuid, "user-uuid");
        assert_eq!(user.identifier.as_deref(), Some("user_123"));
        assert_eq!(user.two_factor_enabled, Some(false));
        assert_eq!(user.permissions, ["websocket.connect", "control.console"]);
    }
}
