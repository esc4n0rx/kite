export type Security = "secure" | "insecure" | "none";

export interface UrlParts {
  /** Domínio, em destaque (sem `www.`). */
  host: string;
  /** O resto (porta, caminho, busca), esmaecido. */
  rest: string;
  security: Security;
}

/** Quebra uma URL para exibição no omnibox fora de edição; `null` se não é uma página web. */
export function urlParts(raw: string): UrlParts | null {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  const path = url.pathname === "/" ? "" : url.pathname;
  return {
    host: url.host.replace(/^www\./, ""),
    rest: `${path}${url.search}${url.hash}`,
    security: url.protocol === "https:" ? "secure" : "insecure",
  };
}
