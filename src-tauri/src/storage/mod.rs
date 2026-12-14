pub mod models;

use crate::errors::{Result, app_error};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static STORAGE_WRITE_LOCK: Mutex<()> = Mutex::new(());

pub struct Storage {
    pub app_data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub home_dir: PathBuf,
    pub ssh_dir: PathBuf,
    pub settings_path: PathBuf,
    pub panels_path: PathBuf,
    pub profiles_path: PathBuf,
}

impl Storage {
    pub fn new(
        app_data_dir: PathBuf,
        log_dir: PathBuf,
        home_dir: PathBuf,
        ssh_dir: PathBuf,
    ) -> Self {
        Self {
            app_data_dir: app_data_dir.clone(),
            log_dir,
            home_dir,
            ssh_dir,
            settings_path: app_data_dir.join("settings.json"),
            panels_path: app_data_dir.join("panels.json"),
            profiles_path: app_data_dir.join("profiles.json"),
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        std::fs::create_dir_all(&self.app_data_dir)?;
        std::fs::create_dir_all(&self.log_dir)?;
        std::fs::create_dir_all(&self.ssh_dir)?;
        Ok(())
    }

    pub fn atomic_write(path: &std::path::Path, contents: &str) -> Result<()> {
        Self::with_write_lock(|| Self::atomic_write_unlocked(path, contents))
    }

    pub(crate) fn with_write_lock<T>(operation: impl FnOnce() -> Result<T>) -> Result<T> {
        let _guard = STORAGE_WRITE_LOCK
            .lock()
            .map_err(|_| app_error("storage_write", "Verrou de stockage indisponible."))?;
        operation()
    }

    fn atomic_write_unlocked(path: &std::path::Path, contents: &str) -> Result<()> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        std::fs::create_dir_all(parent)?;
        let file_name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("data");
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(contents.as_bytes())?;
        temp.as_file().sync_all()?;
        if path.exists() {
            let backup = path.with_file_name(format!("{file_name}.bak"));
            let mut backup_temp = tempfile::NamedTempFile::new_in(parent)?;
            let mut original = std::fs::File::open(path)?;
            std::io::copy(&mut original, &mut backup_temp)?;
            backup_temp.as_file().sync_all()?;
            backup_temp.persist(backup).map_err(|error| error.error)?;
        }
        temp.persist(path).map_err(|error| error.error)?;
        Ok(())
    }

    pub fn read_json<T: serde::de::DeserializeOwned>(
        path: &std::path::Path,
        fallback: T,
    ) -> Result<T> {
        if !path.try_exists()? {
            let backup = path.with_file_name(format!(
                "{}.bak",
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("data")
            ));
            if backup.try_exists()? {
                return Err(app_error(
                    "storage_recovery_required",
                    "Le fichier principal est absent mais une sauvegarde existe.",
                ));
            }
            return Ok(fallback);
        }
        let content = std::fs::read_to_string(path)?;
        Self::parse_json(&content)
    }

    /// Explicit recovery only for a missing primary with a known, valid backup.
    /// No replacement of an existing document, no format migration, and no
    /// mutation of the backup (even when recovery fails).
    pub(crate) fn restore_missing_json<T: serde::de::DeserializeOwned>(
        path: &std::path::Path,
    ) -> Result<()> {
        Self::with_write_lock(|| {
            if path.try_exists()? {
                return Err(app_error(
                    "storage_recovery_conflict",
                    "Le fichier principal existe déjà. Aucun remplacement n'a été effectué.",
                ));
            }
            let mut name = path
                .file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("data"))
                .to_os_string();
            name.push(".bak");
            let backup = path.with_file_name(name);
            if !backup.try_exists()? {
                return Err(app_error(
                    "storage_backup_missing",
                    "Aucune sauvegarde disponible.",
                ));
            }
            let content = std::fs::read_to_string(&backup)?;
            Self::parse_json::<T>(&content)?;
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."));
            let mut temp = tempfile::NamedTempFile::new_in(parent)?;
            temp.write_all(content.as_bytes())?;
            temp.as_file().sync_all()?;
            temp.persist_noclobber(path).map_err(|error| error.error)?;
            Ok(())
        })
    }

    fn parse_json<T: serde::de::DeserializeOwned>(content: &str) -> Result<T> {
        let value: serde_json::Value = serde_json::from_str(content).map_err(|_| {
            app_error(
                "storage_corrupt",
                "Le fichier de données applicative est invalide.",
            )
        })?;
        let version = value
            .get("version")
            .and_then(|value| value.as_u64())
            .ok_or_else(|| {
                app_error(
                    "storage_version",
                    "Version de stockage absente ou invalide.",
                )
            })?;
        if version != 1 {
            return Err(app_error(
                "storage_version",
                "Le format de données applicatives n'est plus compatible.",
            ));
        }
        serde_json::from_value(value).map_err(|_| {
            app_error(
                "storage_corrupt",
                "Le fichier de données applicative est invalide.",
            )
        })
    }

    // Caller must hold STORAGE_WRITE_LOCK; only used by coordinated transactions.
    pub(crate) fn write_json_unlocked<T: serde::Serialize>(
        path: &std::path::Path,
        document: &T,
        fallback_version: u32,
    ) -> Result<()> {
        let mut value = serde_json::to_value(document)
            .map_err(|_| app_error("storage_write", "Écriture impossible."))?;
        let obj = value
            .as_object_mut()
            .ok_or_else(|| app_error("storage_write", "Écriture impossible."))?;
        obj.insert("version".to_string(), serde_json::json!(fallback_version));
        let content = serde_json::to_string_pretty(&value)
            .map_err(|_| app_error("storage_write", "Écriture impossible."))?;
        Self::atomic_write_unlocked(path, &content)
    }

    /// Keep a complete synchronous read-modify-write transaction under one lock.
    /// Never perform asynchronous network work inside this closure.
    pub fn update_json<T, R>(
        path: &std::path::Path,
        fallback: T,
        version: u32,
        update: impl FnOnce(&mut T) -> Result<R>,
    ) -> Result<R>
    where
        T: serde::Serialize + serde::de::DeserializeOwned,
    {
        Self::with_write_lock(|| {
            let mut document = Self::read_json(path, fallback)?;
            let result = update(&mut document)?;
            Self::write_json_unlocked(path, &document, version)?;
            Ok(result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_preserves_previous_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        Storage::atomic_write(&path, "first").unwrap();
        Storage::atomic_write(&path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("settings.json.bak")).unwrap(),
            "first"
        );
    }

    #[test]
    fn concurrent_transactions_do_not_lose_updates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("counter.json");
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for _ in 0..10 {
                        Storage::update_json(
                            &path,
                            serde_json::json!({"version": 1, "count": 0}),
                            1,
                            |doc| {
                                let count = doc["count"].as_u64().unwrap();
                                doc["count"] = serde_json::json!(count + 1);
                                Ok(())
                            },
                        )
                        .unwrap();
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let doc = Storage::read_json(&path, serde_json::Value::Null).unwrap();
        assert_eq!(doc["count"], 80);
    }

    #[test]
    fn failed_transaction_preserves_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("counter.json");
        let original = r#"{"version":1,"count":1}"#;
        Storage::atomic_write(&path, original).unwrap();
        let result: Result<()> = Storage::update_json(&path, serde_json::Value::Null, 1, |doc| {
            doc["count"] = serde_json::json!(2);
            Err(app_error("test_failure", "Synthetic failure"))
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn invalid_version_preserves_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for original in [
            r#"{"data":{"count":12}}"#,
            r#"{"version":0,"data":{"count":12}}"#,
            r#"{"version":"1","data":{"count":12}}"#,
            r#"{"version":4294967297,"data":{"count":12}}"#,
        ] {
            std::fs::write(&path, original).unwrap();
            let result =
                Storage::update_json(&path, serde_json::json!({"version": 1}), 1, |_| Ok(()));
            assert_eq!(result.unwrap_err().code(), "storage_version");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        }
    }

    #[test]
    fn orphan_backup_requires_explicit_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let backup = dir.path().join("settings.json.bak");
        let original = r#"{"version":1,"data":{"count":12}}"#;
        std::fs::write(&backup, original).unwrap();
        let result = Storage::update_json(&path, serde_json::Value::Null, 1, |_| Ok(()));
        assert_eq!(result.unwrap_err().code(), "storage_recovery_required");
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(backup).unwrap(), original);
    }

    #[test]
    fn fresh_document_uses_default() {
        let dir = tempfile::tempdir().unwrap();
        let default = serde_json::json!({"version":1,"data":{}});
        assert_eq!(
            Storage::read_json(&dir.path().join("settings.json"), default.clone()).unwrap(),
            default
        );
    }

    #[test]
    fn explicit_restore_preserves_backup_and_never_replaces_primary() {
        use crate::storage::models::SettingsDocument;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let backup = dir.path().join("settings.json.bak");
        let content = r#"{"version":1,"data":{"close_to_tray":true,"start_with_windows":false}}"#;
        std::fs::write(&backup, content).unwrap();
        Storage::restore_missing_json::<SettingsDocument>(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), content);
        std::fs::write(&path, "existing data").unwrap();
        let result = Storage::restore_missing_json::<SettingsDocument>(&path);
        assert_eq!(result.unwrap_err().code(), "storage_recovery_conflict");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "existing data");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), content);
    }

    #[test]
    fn recovery_rejects_missing_invalid_or_future_backup() {
        use crate::storage::models::ProfilesDocument;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let backup = dir.path().join("profiles.json.bak");
        assert_eq!(
            Storage::restore_missing_json::<ProfilesDocument>(&path)
                .unwrap_err()
                .code(),
            "storage_backup_missing"
        );
        for (content, code) in [
            ("not json", "storage_corrupt"),
            (r#"{"version":1,"data":{"wrong":[]}}"#, "storage_corrupt"),
            (r#"{"version":2,"data":{"profiles":[]}}"#, "storage_version"),
        ] {
            std::fs::write(&backup, content).unwrap();
            assert_eq!(
                Storage::restore_missing_json::<ProfilesDocument>(&path)
                    .unwrap_err()
                    .code(),
                code
            );
            assert!(!path.exists());
            assert_eq!(std::fs::read_to_string(&backup).unwrap(), content);
        }
    }

    #[test]
    fn concurrent_recovery_never_overwrites_a_winner() {
        use crate::storage::models::ProfilesDocument;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let backup = dir.path().join("profiles.json.bak");
        let content = r#"{"version":1,"data":{"profiles":[]}}"#;
        std::fs::write(&backup, content).unwrap();
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || Storage::restore_missing_json::<ProfilesDocument>(&path))
            })
            .collect();
        let successes = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .filter(Result::is_ok)
            .count();
        assert_eq!(successes, 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), content);
    }

    #[test]
    fn concurrent_writes_remain_complete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    Storage::atomic_write(&path, &i.to_string().repeat(4096)).unwrap();
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let contents = std::fs::read_to_string(&path).unwrap();
        assert_eq!(contents.len(), 4096);
        assert!(contents.bytes().all(|byte| byte == contents.as_bytes()[0]));
    }
}
