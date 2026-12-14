use crate::errors::{Result, app_error};
use crate::storage::models::PanelConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConsoleScope<'a> {
    pub panel_id: &'a str,
    pub identifier: &'a str,
    pub server_id: &'a str,
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn denied() -> crate::errors::AppError {
    app_error(
        "console_scope",
        "Cette fenêtre ne peut accéder qu'au serveur sélectionné.",
    )
}

// A length-prefixed tuple avoids collisions when IDs themselves contain '-'.
pub(crate) fn label(panel: &str, identifier: &str, server_id: &str) -> Result<String> {
    if ![panel, identifier, server_id]
        .into_iter()
        .all(valid_segment)
    {
        return Err(denied());
    }
    Ok(format!(
        "console-{}-{}-{panel}{identifier}{server_id}",
        panel.len(),
        identifier.len()
    ))
}

pub(crate) fn for_window(label_value: &str) -> Result<Option<ConsoleScope<'_>>> {
    if label_value == "main" {
        return Ok(None);
    }
    let rest = label_value.strip_prefix("console-").ok_or_else(denied)?;
    let (panel_len, rest) = rest.split_once('-').ok_or_else(denied)?;
    let (identifier_len, rest) = rest.split_once('-').ok_or_else(denied)?;
    let panel_len: usize = panel_len.parse().map_err(|_| denied())?;
    let identifier_len: usize = identifier_len.parse().map_err(|_| denied())?;
    let panel = rest.get(..panel_len).ok_or_else(denied)?;
    let rest = rest.get(panel_len..).ok_or_else(denied)?;
    let identifier = rest.get(..identifier_len).ok_or_else(denied)?;
    let server_id = rest.get(identifier_len..).ok_or_else(denied)?;
    if label(panel, identifier, server_id)? != label_value {
        return Err(denied());
    }
    Ok(Some(ConsoleScope {
        panel_id: panel,
        identifier,
        server_id,
    }))
}

pub(crate) fn require_panel<'a>(window: &'a str, id: &str) -> Result<Option<ConsoleScope<'a>>> {
    let scope = for_window(window)?;
    if scope.as_ref().is_some_and(|scope| scope.panel_id != id) {
        return Err(denied());
    }
    Ok(scope)
}

pub(crate) fn require_api_identifier(
    scope: Option<&ConsoleScope<'_>>,
    panel: &PanelConfig,
    identifier: &str,
) -> Result<()> {
    if let Some(scope) = scope {
        let version = panel.pterodactyl_version.trim_start_matches('v');
        let is_v2 = panel.provider.eq_ignore_ascii_case("pterodactyl")
            && (version == "2" || version.starts_with("2."));
        let expected = if is_v2 {
            scope.server_id
        } else {
            scope.identifier
        };
        if scope.panel_id != panel.id || expected != identifier {
            return Err(denied());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::PanelsDocument;

    #[test]
    fn tuple_labels_are_unambiguous_and_roundtrip() {
        let a = label("a-b", "c", "full-id").unwrap();
        let b = label("a", "b-c", "full-id").unwrap();
        assert_ne!(a, b);
        assert_eq!(
            for_window(&a).unwrap(),
            Some(ConsoleScope {
                panel_id: "a-b",
                identifier: "c",
                server_id: "full-id"
            })
        );
        assert!(label("a/b", "c", "id").is_err());
        assert!(for_window("console-999999999999999999999-1-a").is_err());
        assert!(for_window("console-1-1-é").is_err());
        assert!(for_window("console-01-1-abc").is_err());
        assert!(for_window("untrusted").is_err());
        assert!(for_window("main").unwrap().is_none());
    }

    #[test]
    fn detached_console_rejects_other_panels_and_servers() {
        let value = label("panel-a", "server-a", "full-id").unwrap();
        assert!(require_panel(&value, "panel-b").is_err());
        let mut panel = PanelsDocument::default().data.panels.remove(0);
        panel.id = "panel-a".into();
        let scope = require_panel(&value, "panel-a").unwrap();
        assert!(require_api_identifier(scope.as_ref(), &panel, "server-b").is_err());
        assert!(require_api_identifier(scope.as_ref(), &panel, "server-a").is_ok());
        assert!(require_api_identifier(None, &panel, "server-b").is_ok());
    }

    #[test]
    fn api_alias_must_match_provider_version() {
        let mut panel = PanelsDocument::default().data.panels.remove(0);
        let value = label(&panel.id, "short-id", "full-id").unwrap();
        let scope = for_window(&value).unwrap();
        assert!(require_api_identifier(scope.as_ref(), &panel, "short-id").is_ok());
        assert!(require_api_identifier(scope.as_ref(), &panel, "full-id").is_err());
        panel.provider = "pterodactyl".into();
        panel.pterodactyl_version = "2".into();
        assert!(require_api_identifier(scope.as_ref(), &panel, "full-id").is_ok());
        assert!(require_api_identifier(scope.as_ref(), &panel, "short-id").is_err());
        assert!(require_api_identifier(scope.as_ref(), &panel, "another-id").is_err());
        panel.id = "other-panel".into();
        assert!(require_api_identifier(scope.as_ref(), &panel, "full-id").is_err());
    }
}
