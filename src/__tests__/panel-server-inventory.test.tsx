// @vitest-environment jsdom
import { expect, test } from "vitest";
import { backupStatus } from "@/components/panel-server-inventory";
test("backup status never invents success for legacy responses", () => {
  expect(backupStatus({is_successful: true})).toBe("Réussie");
  expect(backupStatus({is_successful: false, completed_at: "2026-01-01"})).toBe("Échec");
  expect(backupStatus({is_successful: false})).toBe("Non terminée");
  expect(backupStatus({completed_at: "2026-01-01"})).toBe("Terminée (résultat non fourni)");
});
