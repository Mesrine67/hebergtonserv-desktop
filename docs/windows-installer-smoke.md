# Windows installer upgrade smoke — #154

Use a disposable Windows Sandbox session to install one published stable MSI, launch it, upgrade to a newer published stable MSI and check native window readiness and synthetic version-one settings preservation. No host application installation or uninstall takes place. The input folder contains only the two verified installers and guest script; it is mapped read-only. The output folder is unique and contains the JSON report and installer logs. Networking and clipboard are disabled. Windows Sandbox must already be enabled; no script enables it or changes runner settings.

Prepare using local release staging directories (each MSI is checked against the exact published GitHub asset digest and size):

```powershell
./scripts/prepare-msi-smoke.ps1 -BaselineTag v0.4.41 -CandidateTag v0.5.0 -BaselineDirectory 'E:\DevCaches\hebergtonserv-desktop\releases\48365809117-1' -CandidateDirectory 'E:\DevCaches\hebergtonserv-desktop\releases\48502224121-1'
```

Open the generated `upgrade.wsb` manually, or add `-Launch` to prepare and open the sandbox. Never launch the guest script on the host. A result is valid only when `output/report.json` exists and status is success. Time and memory are observations, not performance thresholds; the window check does not prove that every IPC route or UI interaction works. A missing WebView2 runtime or required online installer dependency is an explicit test failure in this offline environment, not evidence that the MSI itself is broken.

Remaining work: verify the independent NSIS install/upgrade scenario below, cryptographic updater signature verification through the running Tauri application and real updater transport, Stable/Preview isolation and detached console IPC interaction. The MSI smoke does not substitute for these tests. No credentials, real panel or host profile is used.

## NSIS smoke (separate clean Sandbox session)

The same preparation and guest scripts support `-InstallerType NSIS`, which verifies the exact x64 setup executables against the published assets, maps them read-only and uses the documented Tauri NSIS `/S` flag. The default remains MSI. The guest checks both installed versions, native window readiness, and synthetic settings preservation; NSIS exit codes are reported in JSON, not MSI verbose logs. Use a new disposable session, never run it over the host or a prior MSI test session.

```powershell
./scripts/prepare-msi-smoke.ps1 -InstallerType NSIS -BaselineTag v0.4.41 -CandidateTag v0.5.0 -BaselineDirectory 'E:\DevCaches\hebergtonserv-desktop\releases\48365809117-1' -CandidateDirectory 'E:\DevCaches\hebergtonserv-desktop\releases\48502224121-1'
```

Source: https://v2.tauri.app/distribute/microsoft-store/. The report must finish with success before NSIS compatibility can be claimed. Neither offline upgrade scenario exercises the network updater or verifies an updater signature cryptographically in the installed app.
