// Cherche les failles connues des crates compilées pour Windows, dans OSV.dev (base RustSec comprise).
import { execFileSync } from "node:child_process";

const tree = execFileSync("cargo", [
  "tree", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--target", "x86_64-pc-windows-msvc",
  "--edges", "normal,build", "--prefix", "none", "--format", "{p}",
], { encoding: "utf8", maxBuffer: 1 << 26 });
// « nom v1.2.3 » ; une crate locale est suivie de son dossier, elle est ignorée.
const crates = [...new Set(tree.split(/\r?\n/).filter((l) => !/\([^)]*[\\/]/.test(l)).map((l) => l.match(/^(\S+) v(\S+)/)?.slice(1, 3).join("@")).filter(Boolean))];
if (crates.length < 50) throw new Error(`Liste de crates suspecte : ${crates.length} seulement.`);

const ask = async (path, body) => {
  const r = await fetch(`https://api.osv.dev/v1/${path}`, { method: body ? "POST" : "GET", body: body && JSON.stringify(body), signal: AbortSignal.timeout(30000) });
  if (!r.ok) throw new Error(`OSV.dev a répondu ${r.status}.`);
  return r.json();
};
const { results } = await ask("querybatch", {
  queries: crates.map((c) => { const i = c.lastIndexOf("@"); return { package: { ecosystem: "crates.io", name: c.slice(0, i) }, version: c.slice(i + 1) }; }),
});
if (results?.length !== crates.length) throw new Error("Réponse d'OSV.dev incomplète.");

const found = new Map();
results.forEach((r, i) => r.vulns?.forEach((v) => found.set(v.id, [...(found.get(v.id) ?? []), crates[i]])));
let bad = 0;
const seen = new Set();
// RUSTSEC d'abord : la même faille existe souvent aussi sous un numéro GHSA.
for (const id of [...found.keys()].sort().reverse()) {
  const v = await ask(`vulns/${id}`);
  if (v.withdrawn || [id, ...(v.aliases ?? [])].some((a) => seen.has(a))) continue;
  [id, ...(v.aliases ?? [])].forEach((a) => seen.add(a));
  const kind = v.affected?.map((a) => a.database_specific?.informational).find(Boolean);
  const note = kind === "unmaintained" || kind === "notice";
  if (!note) bad++;
  console.log(`${note ? "À noter" : "FAILLE "}  ${found.get(id).join(", ")} : ${v.summary ?? id} (https://osv.dev/${id})`);
}
console.log(`${crates.length} crates vérifiées, ${bad} faille${bad > 1 ? "s" : ""}.`);
process.exitCode = bad ? 1 : 0;
