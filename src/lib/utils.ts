import { clsx, type ClassValue } from "clsx";

/** Junta classes ignorando valores falsos (`cn("a", cond && "b")`); aceita listas e objetos. */
export function cn(...parts: ClassValue[]): string {
  return clsx(parts);
}
