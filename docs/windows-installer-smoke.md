# Windows MSI upgrade smoke — #154

Use a disposable Windows Sandbox session to install one published stable MSI, launch it, upgrade to a newer published stable MSI and check native window readiness and synthetic version-one settings preservation. No host application installation or uninstall takes place. The input folder contains only the two verified installers and guest script; it is mapped read-only. The output folder is unique and contains the JSON report and installer logs. Networking and clipboard are disabled. Windows Sandbox must already be enabled; no script enables it or changes runner settings.

Prepare using local release staging directories (each MSI is checked against the exact published GitHub asset digest and size):

```powershell
./scripts/prepare-msi-smoke.ps1 -BaselineTag v0.4.41 -CandidateTag v0.5.0 -BaselineDirectory 'E:\DevCaches\hebergtonserv-desktop\releases\48365809117-1' -CandidateDirectory 'E:\DevCaches\hebergtonserv-desktop\releases\48502224121-1'
```

Open the generated `upgrade.wsb` manually, or add `-Launch` to prepare and open the sandbox. Never launch the guest script on the host. A result is valid only when `output/report.json` exists and status is success. Time and memory are observations, not performance thresholds; the window check does not prove that every IPC route or UI interaction works. A missing WebView2 runtime or required online installer dependency is an explicit test failure in this offline environment, not evidence that the MSI itself is broken.

Remaining work: independent NSIS install/upgrade, cryptographic updater signature verification through the running Tauri application and real updater transport, Stable/Preview isolation and detached console IPC interaction. The MSI smoke does not substitute for these tests. No credentials, real panel or host profile is used.
