import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/error-message";
import { commands, type PanelBackup } from "@/lib/tauri";

export function backupStatus(backup: Pick<PanelBackup, "is_successful" | "completed_at">): string {
  if (backup.is_successful === true) return "Réussie";
  if (backup.is_successful === false && backup.completed_at) return "Échec";
  if (backup.is_successful === false || !backup.completed_at) return "Non terminée";
  return "Terminée (résultat non fourni)";
}

export function PanelServerInventory({ panelId, serverId }: { panelId: string; serverId: string }) {
  const [page, setPage] = useState(1);
  const backups = useQuery({ queryKey: ["panel-backups", panelId, serverId, page], queryFn: () => commands.listPanelServerBackups(panelId, serverId, page), retry: false, staleTime: 30_000 });
  const allocations = useQuery({ queryKey: ["panel-allocations", panelId, serverId], queryFn: () => commands.listPanelServerAllocations(panelId, serverId), retry: false, staleTime: 30_000 });
  const data = backups.data?.value;
  return <section aria-label="Inventaire du serveur" className="space-y-4 text-xs">
    <div className="flex items-center justify-between gap-2">
      <span className="text-muted-foreground">Lecture seule</span>
      <Button size="sm" variant="outline" disabled={backups.isFetching || allocations.isFetching} onClick={() => { void backups.refetch(); void allocations.refetch(); }}>Actualiser</Button>
    </div>
    <div aria-live="polite">
      <h3 className="mb-2 font-semibold">Sauvegardes</h3>
      {backups.isPending ? <p>Chargement…</p> : backups.isError ? <p role="alert" className="text-destructive">{errorMessage(backups.error)}</p> : !backups.data?.supported ? <p className="text-muted-foreground">{backups.data?.message ?? "Non pris en charge."}</p> : data && <>
        {!data.backups.length ? <p className="text-muted-foreground">Aucune sauvegarde sur cette page.</p> : <ul className="max-h-52 space-y-1 overflow-auto">
          {data.backups.map(backup => <li key={backup.uuid} className="rounded border p-2">
            <p className="break-all font-medium">{backup.name}</p>
            <p className="text-muted-foreground">{backupStatus(backup)} · {new Intl.NumberFormat("fr-FR").format(backup.bytes)} octets{backup.is_locked ? " · Verrouillée" : ""}</p>
            {backup.created_at && <p className="break-all text-muted-foreground">{backup.created_at}</p>}
          </li>)}
        </ul>}
        <div className="mt-2 flex items-center justify-between gap-1">
          <Button size="sm" variant="ghost" disabled={page <= 1 || backups.isFetching} onClick={() => setPage(current => Math.max(1,current - 1))}>Précédent</Button>
          <span>Page {page}/{data.total_pages}{data.total_pages > 100 ? " (limite 100)" : ""}</span>
          <Button size="sm" variant="ghost" disabled={page >= Math.min(data.total_pages, 100) || backups.isFetching} onClick={() => setPage(current => Math.min(100,current + 1))}>Suivant</Button>
        </div>
      </>}
      {backups.isError && page > 1 && <Button size="sm" variant="ghost" onClick={() => setPage(1)}>Revenir à la première page</Button>}
    </div>
    <div aria-live="polite">
      <h3 className="mb-2 font-semibold">Allocations réseau</h3>
      {allocations.isPending ? <p>Chargement…</p> : allocations.isError ? <p role="alert" className="text-destructive">{errorMessage(allocations.error)}</p> : !allocations.data?.supported ? <p className="text-muted-foreground">{allocations.data?.message ?? "Non pris en charge."}</p> : !allocations.data.value?.length ? <p className="text-muted-foreground">Aucune allocation.</p> : <ul className="max-h-52 space-y-1 overflow-auto">
        {allocations.data.value.map(item => <li key={item.id} className="rounded border p-2">
          <p className="break-all font-mono">{item.ip.includes(":") ? `[${item.ip}]` : item.ip}:{item.port}{item.is_default ? " · Principale" : ""}</p>
          {item.ip_alias && <p className="break-all text-muted-foreground">{item.ip_alias}</p>}
        </li>)}
      </ul>}
    </div>
  </section>;
}
