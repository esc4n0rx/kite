const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** `1536` → `"1,5 KB"`; sem casas decimais acima de 100 e em bytes. */
export function formatBytes(value: number | null | undefined): string {
  if (value == null) return "";
  let n = value;
  let unit = 0;
  while (n >= 1024 && unit < UNITS.length - 1) {
    n /= 1024;
    unit++;
  }
  const digits = unit === 0 || n >= 100 ? 0 : 1;
  return `${n.toFixed(digits).replace(".", ",")} ${UNITS[unit]}`;
}

/** Tempo restante curto: `"45 s"`, `"3 min"`, `"1 h 20 min"`. */
export function formatDuration(seconds: number | null | undefined): string {
  if (seconds == null) return "";
  if (seconds < 60) return `${seconds} s`;
  if (seconds < 3600) return `${Math.ceil(seconds / 60)} min`;
  return `${Math.floor(seconds / 3600)} h ${Math.ceil((seconds % 3600) / 60)} min`;
}
