export function recoveryRequired(error: unknown): boolean {
  return typeof error === "object" && error !== null && "code" in error && error.code === "storage_recovery_required";
}

export function recoveryErrorMessage(error: unknown): string {
  if (typeof error === "object" && error !== null && "message" in error && typeof error.message === "string") return error.message;
  return typeof error === "string" ? error : "Impossible de lire ou restaurer les données locales.";
}
