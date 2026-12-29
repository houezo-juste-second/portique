// Construit, signe et publie une version sur GitHub : npm run publier -- "Ce qui change"
// Sous Windows, npm coupe un texte de plusieurs lignes : écris « | » pour aller à la ligne.
// La clé de signature reste dans %USERPROFILE%\.portique-cle et n'est jamais affichée.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const run = (exe, args, env) => execFileSync(exe, args, { stdio: "inherit", env: { ...process.env, ...env } });
const read = (exe, args) => execFileSync(exe, args, { encoding: "utf8" }).trim();
const stop = (m) => { console.error(m); process.exit(1); };

const notes = process.argv[2]?.split("|").map((l) => l.trim()).join("\n").trim();
const only = process.argv.includes("--sans-construire");
if (!notes) stop('Décris la version : npm run publier -- "Ce qui change"');
const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const conf = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
if (conf.version !== version) stop("package.json et tauri.conf.json n'ont pas la même version.");
const key = join(homedir(), ".portique-cle", "portique.key");
if (!existsSync(key)) stop(`Clé de signature introuvable : ${key}`);
const own = join(process.env.LOCALAPPDATA ?? "", "Programs", "gh", "bin", "gh.exe");
const gh = existsSync(own) ? own : "gh";

// On ne publie que ce qui est déjà en ligne : le code et l'installateur doivent correspondre.
if (read("git", ["status", "--porcelain"])) stop("Enregistre d'abord tes modifications dans git.");
run("git", ["fetch", "-q"]);
const head = read("git", ["rev-parse", "HEAD"]);
if (head !== read("git", ["rev-parse", "@{upstream}"])) stop("Envoie d'abord ton travail sur GitHub.");

if (!only) run(process.execPath, [process.env.npm_execpath, "run", "app:build"], { TAURI_SIGNING_PRIVATE_KEY: key, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "" });
const name = `Portique_${version}_x64-setup.exe`;
const file = `src-tauri/target/release/bundle/nsis/${name}`;
const repo = "houezo-juste-second/portique";
writeFileSync("src-tauri/target/latest.json", JSON.stringify({
  version, notes, pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature: readFileSync(`${file}.sig`, "utf8"), url: `https://github.com/${repo}/releases/download/v${version}/${name}` } },
}, null, 2));
run(gh, ["release", "create", `v${version}`, file, "src-tauri/target/latest.json", "--repo", repo, "--target", head, "--title", `Portique ${version}`, "--notes", notes]);
