//! Read-only, bounded Client API inventory parsers.
use crate::errors::{Result, app_error};
use crate::providers::models::{PanelAllocation, PanelBackup, PanelBackupPage};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

const MAX_BACKUP_PAGE: u32 = 100;
const MAX_BACKUP_ROWS: usize = 50;
const MAX_ALLOCATIONS: usize = 512;

fn invalid_response() -> crate::errors::AppError {
    app_error(
        "api_invalid_response",
        "Réponse d'inventaire invalide ou trop volumineuse.",
    )
}

fn validate_identifier(identifier: &str) -> Result<()> {
    if identifier.is_empty()
        || identifier.len() > 128
        || !identifier
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(app_error(
            "api_invalid_request",
            "Identifiant serveur invalide.",
        ));
    }
    Ok(())
}

pub(crate) fn backup_path(identifier: &str, page: u32) -> Result<String> {
    validate_identifier(identifier)?;
    if !(1..=MAX_BACKUP_PAGE).contains(&page) {
        return Err(app_error(
            "api_invalid_request",
            "Page de sauvegardes invalide.",
        ));
    }
    Ok(format!(
        "/api/client/servers/{identifier}/backups?page={page}"
    ))
}

pub(crate) fn allocation_path(identifier: &str) -> Result<String> {
    validate_identifier(identifier)?;
    Ok(format!(
        "/api/client/servers/{identifier}/network/allocations"
    ))
}

#[derive(Deserialize)]
struct Row<T> {
    attributes: T,
}
#[derive(Deserialize)]
struct BackupResponse {
    data: Vec<Row<PanelBackup>>,
    meta: BackupMeta,
}
#[derive(Deserialize)]
struct BackupMeta {
    pagination: BackupPagination,
}
#[derive(Deserialize)]
struct BackupPagination {
    current_page: u32,
    total_pages: u32,
}
#[derive(Deserialize)]
struct AllocationResponse {
    data: Vec<Row<PanelAllocation>>,
}

pub(crate) fn parse_backups(value: Value, requested_page: u32) -> Result<PanelBackupPage> {
    let response: BackupResponse = serde_json::from_value(value).map_err(|_| invalid_response())?;
    let pagination = response.meta.pagination;
    let total = if pagination.total_pages == 0 && response.data.is_empty() && requested_page == 1 {
        1
    } else {
        pagination.total_pages
    };
    if requested_page == 0
        || requested_page > MAX_BACKUP_PAGE
        || pagination.current_page != requested_page
        || total < requested_page
        || response.data.len() > MAX_BACKUP_ROWS
    {
        return Err(invalid_response());
    }
    let mut ids = HashSet::new();
    let mut backups = Vec::with_capacity(response.data.len());
    for row in response.data {
        let backup = row.attributes;
        let uuid = uuid::Uuid::parse_str(&backup.uuid).map_err(|_| invalid_response())?;
        if !ids.insert(uuid)
            || backup.name.len() > 512
            || backup.name.trim().is_empty()
            || backup
                .created_at
                .as_ref()
                .is_some_and(|date| date.len() > 64)
            || backup
                .completed_at
                .as_ref()
                .is_some_and(|date| date.len() > 64)
        {
            return Err(invalid_response());
        }
        backups.push(backup);
    }
    Ok(PanelBackupPage {
        backups,
        current_page: requested_page,
        total_pages: total,
    })
}

pub(crate) fn parse_allocations(value: Value) -> Result<Vec<PanelAllocation>> {
    let response: AllocationResponse =
        serde_json::from_value(value).map_err(|_| invalid_response())?;
    if response.data.len() > MAX_ALLOCATIONS {
        return Err(invalid_response());
    }
    let mut ids = HashSet::new();
    let mut allocations = Vec::with_capacity(response.data.len());
    for row in response.data {
        let item = row.attributes;
        if item.id == 0
            || !ids.insert(item.id)
            || item.port == 0
            || item.ip.parse::<std::net::IpAddr>().is_err()
            || item
                .ip_alias
                .as_ref()
                .is_some_and(|alias| alias.len() > 256)
        {
            return Err(invalid_response());
        }
        allocations.push(item);
    }
    Ok(allocations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn backup_page() -> Value {
        json!({"data":[{"attributes":{"uuid":"d9a25dd1-2df5-4e20-81d0-044dfa0f4e3b","name":"Example","bytes":42,"created_at":"2026-01-01T00:00:00Z","completed_at":null,"ignored_files":["private.txt"],"checksum":"fixture"}}],"meta":{"pagination":{"current_page":1,"total_pages":2}}})
    }
    #[test]
    fn backup_v1_and_v2_project_only_display_fields() {
        let v1 = parse_backups(backup_page(), 1).unwrap();
        assert_eq!(v1.backups[0].is_successful, None);
        assert_eq!(v1.total_pages, 2);
        let mut v2 = backup_page();
        v2["data"][0]["attributes"]["is_successful"] = json!(true);
        v2["data"][0]["attributes"]["is_locked"] = json!(false);
        let page = parse_backups(v2, 1).unwrap();
        assert_eq!(page.backups[0].is_successful, Some(true));
        let serialized = serde_json::to_string(&page).unwrap();
        assert!(!serialized.contains("private.txt"));
        assert!(!serialized.contains("checksum"));
    }
    #[test]
    fn backup_pagination_and_duplicates_fail_closed() {
        assert!(parse_backups(backup_page(), 2).is_err());
        let mut duplicate = backup_page();
        let row = duplicate["data"][0].clone();
        duplicate["data"].as_array_mut().unwrap().push(row);
        assert!(parse_backups(duplicate, 1).is_err());
        assert!(parse_backups(json!({"data":[]}), 1).is_err());
        assert!(
            parse_backups(
                json!({"data":[],"meta":{"pagination":{"current_page":1,"total_pages":0}}}),
                1
            )
            .unwrap()
            .backups
            .is_empty()
        );
    }
    #[test]
    fn allocations_reject_bad_ports_ips_and_duplicates() {
        let good = json!({"data":[{"attributes":{"id":1,"ip":"192.0.2.1","ip_alias":null,"port":25565,"is_default":true,"notes":"private note"}},{"attributes":{"id":2,"ip":"2001:db8::1","ip_alias":"example.test","port":25566,"is_default":false}}]});
        let rows = parse_allocations(good.clone()).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            !serde_json::to_string(&rows)
                .unwrap()
                .contains("private note")
        );
        for (field, value) in [
            ("port", json!(0)),
            ("port", json!(65536)),
            ("ip", json!("https://example.test")),
            ("id", json!(2)),
        ] {
            let mut bad = good.clone();
            bad["data"][0]["attributes"][field] = value;
            assert!(parse_allocations(bad).is_err());
        }
    }
    #[test]
    fn paths_are_fixed_and_bounded() {
        assert_eq!(
            backup_path("server-id", 2).unwrap(),
            "/api/client/servers/server-id/backups?page=2"
        );
        assert_eq!(
            allocation_path("server-id").unwrap(),
            "/api/client/servers/server-id/network/allocations"
        );
        assert!(backup_path("../other", 1).is_err());
        assert!(backup_path("server-id", 0).is_err());
        assert!(backup_path("server-id", 101).is_err());
        assert!(allocation_path("server?id=other").is_err());
    }
}
