/** Native IPC rejects with plain AppError objects, not JavaScript Error instances. */
export function errorMessage(error: unknown): string {
  const message = typeof error === "string"
    ? error
    : typeof error === "object" && error !== null && "message" in error && typeof error.message === "string"
      ? error.message
      : "The request failed. See Diagnostics for details.";
  return (message.trim() || "The request failed. See Diagnostics for details.")
    .replace(/https?:\/\/\S+/g, "[URL]")
    .slice(0, 300);
}
