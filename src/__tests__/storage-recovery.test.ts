import { expect, test } from "vitest";
import { recoveryRequired, recoveryErrorMessage } from "@/lib/storage-recovery";
test("only explicit orphan-backup error permits the recovery UI", () => {
  expect(recoveryRequired({ code: "storage_recovery_required" })).toBe(true);
  for (const error of [null, "storage_recovery_required", { code: "storage_version" }, { code: "storage_corrupt" }, { code: "io_error" }]) expect(recoveryRequired(error)).toBe(false);
});
test("structured errors display a meaningful message", () => {
  expect(recoveryErrorMessage({ code: "storage_version", message: "Format incompatible." })).toBe("Format incompatible.");
  expect(recoveryErrorMessage({ code: "io_error" })).not.toBe("[object Object]");
});
