# Storage transactions — #151

All settings/profile/panel JSON mutations now use a synchronous read-modify-write lock. Network requests stay outside the lock; panel checks re-read current state and reject a changed destination/configuration. Temporary files, synced backup and atomic replacement are preserved. Tests use temporary directories only. This is process-local serialization, not a cross-process transaction or automatic backup recovery. Panel login and deletion now capture the previous credential in zeroizing memory and compensate a failed JSON write. Token writes share the process-local storage lock; Credential Manager failures are explicit rather than ignored. Mocked tests cover commit, apply and compensation failures. This is best-effort compensation, not crash-atomic coordination: startup reconciliation, migrations and recovery remain separate work. Never restore a backup over an unknown newer format.

Missing, malformed or unsupported document versions fail closed. A missing primary with an existing backup requires explicit recovery. Only genuinely new documents use defaults. No undocumented migration or automatic restoration is attempted.

## Explicit orphan-backup recovery

Settings and SSH profiles can be restored from an existing `.bak` only on an explicit request. Rust validates the typed version-one document, syncs a unique temporary file, and publishes it with no-clobber semantics while holding the storage lock. The backup remains unchanged. Existing, invalid or unsupported primaries are never overwritten; panel documents are deliberately excluded because credential reconciliation is not yet implemented. Autostart registration is not changed by restoring JSON. Migration of unknown formats and crash reconciliation remain open.
