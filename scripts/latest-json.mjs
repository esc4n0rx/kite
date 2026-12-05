// Monta o `latest.json` que o atualizador do Kite lê, a partir do instalador e da assinatura.
// Uso: node scripts/latest-json.mjs <pasta-do-instalador> <tag>
import console from "node:console";
import process from "node:process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const REPOSITORY = "https://github.com/esc4n0rx/kite";

const [directory, tag] = process.argv.slice(2);
if (!directory || !/^v\d+\.\d+\.\d+/.test(tag ?? "")) {
  console.error("uso: node scripts/latest-json.mjs <pasta> <vX.Y.Z>");
  process.exit(1);
}

const version = tag.slice(1);
const installer = readdirSync(directory).find(
  (name) => name.includes(`_${version}_`) && name.endsWith("-setup.exe"),
);
if (!installer) {
  console.error(`nenhum instalador da versão ${version} em ${directory}`);
  process.exit(1);
}

const manifest = {
  version,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: readFileSync(join(directory, `${installer}.sig`), "utf8").trim(),
      url: `${REPOSITORY}/releases/download/${tag}/${encodeURIComponent(installer)}`,
    },
  },
};
writeFileSync(join(directory, "latest.json"), JSON.stringify(manifest, null, 2));
console.log(`latest.json para ${installer}`);
