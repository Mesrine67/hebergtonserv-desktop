import type { PanelConfig, PanelServer } from "@/lib/tauri";

/** An explicit panel id must never silently fall back to another account. */
export function resolvePanel(panels: PanelConfig[] | undefined, requestedId: string | null): PanelConfig | undefined {
  if (!panels?.length) return undefined;
  if (requestedId !== null) return panels.find((panel) => panel.id === requestedId);
  return panels.find((panel) => panel.status === "ok") ?? panels[0];
}

export function consoleRoute(panelId: string, serverIdentifier: string): string {
  return `/panel/servers/${encodeURIComponent(serverIdentifier)}?panel=${encodeURIComponent(panelId)}`;
}

export function serverSectionRoute(panelId: string, serverIdentifier: string, section: "console" | "files" | "databases"): string {
  const suffix = section === "console" ? "" : `/${section}`;
  return `${consoleRoute(panelId, serverIdentifier).split("?")[0]}${suffix}?panel=${encodeURIComponent(panelId)}`;
}

export function serverListRoute(panelId: string | null): string {
  return panelId ? `/panel/servers?panel=${encodeURIComponent(panelId)}` : "/panel/servers";
}

/** Pterodactyl API 2 routes use the full UUID; v1/WISP use the short identifier. */
export function serverApiIdentifier(panel: Pick<PanelConfig, "provider" | "pterodactyl_version">, server: Pick<PanelServer, "id" | "identifier">): string {
  return panel.provider.toLowerCase() === "pterodactyl" && /^v?2(\.|$)/.test(panel.pterodactyl_version) ? server.id : server.identifier;
}
