export function formatReleaseDate(value: unknown, unavailable: string): string {
  if (typeof value !== "string" || !value.trim()) return unavailable;
  const date = new Date(value);
  return Number.isFinite(date.getTime()) ? new Intl.DateTimeFormat("en", { dateStyle: "medium" }).format(date) : unavailable;
}
