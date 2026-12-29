// Données de démonstration : servent à travailler l'interface dans un navigateur, absentes de l'application construite.
import type { Entry, ForgeState, Package, Phase, Project, Snapshot, Session } from "./client";

const empty = new URLSearchParams(location.search).has("vide");
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const project = (id: string, over: Partial<Project>): Project => ({
  id, dir: `C:\\dev\\${id}`, name: id, script: "dev", port: null, services: [], containers: [], compose: false, openBrowser: true,
  detected: { exists: true, pm: "pnpm", scripts: { dev: "next dev", build: "next build", test: "vitest" }, framework: "Next.js", composeFile: null, needsInstall: false },
  phase: { kind: "stopped" }, trusted: true, expectedPort: 3000, livePorts: [], conflict: false, links: [], since: null, tasks: [], git: { branch: "main", upstream: true, ahead: 0, behind: 0, changed: 0 }, ...over,
});

const s: Snapshot = {
  projects: empty ? [] : [
    project("boutique", { git: { branch: "main", upstream: true, ahead: 2, behind: 1, changed: 4 }, phase: { kind: "running" }, livePorts: [3000], since: Date.now() - 42 * 60000, services: ["MongoDB"],
      links: [{ kind: "service", name: "MongoDB Server", state: "running" }, { kind: "container", name: "redis-cache", state: "running" }], containers: ["redis-cache"] }),
    project("api-client", { expectedPort: 8080, compose: true, links: [{ kind: "compose", name: "Compose 0/2", state: "stopped" }],
      detected: { exists: true, pm: "npm", scripts: { "start:dev": "nest start --watch" }, framework: "NestJS", composeFile: "compose.yml", needsInstall: true }, script: "start:dev", trusted: false }),
    project("blog", { conflict: true }),
    project("tableau-de-bord", { phase: { kind: "failed", message: "Le script s'est arrêté avec le code 1." }, expectedPort: 5173 }),
  ],
  ports: empty ? [] : [
    { port: 135, pid: 1100, process: "svchost", path: null, startedAt: null, network: true, http: false, owner: { kind: "system" } },
    { port: 445, pid: 4, process: "System", path: null, startedAt: null, network: true, http: false, owner: { kind: "system" } },
    { port: 3000, pid: 9120, process: "node", path: "C:\\nvm4w\\nodejs\\node.exe", startedAt: "1", network: true, http: true, owner: { kind: "project", id: "boutique", name: "boutique" } },
    { port: 4321, pid: 7788, process: "node", path: "C:\\nvm4w\\nodejs\\node.exe", startedAt: "1", network: false, http: true, owner: { kind: "app" } },
    { port: 6379, pid: 5012, process: "com.docker.backend", path: "C:\\Program Files\\Docker\\Docker\\resources\\com.docker.backend.exe", startedAt: "1", network: true, http: false, owner: { kind: "container", name: "redis-cache" } },
    { port: 27017, pid: 3300, process: "mongod", path: "C:\\Program Files\\MongoDB\\Server\\8.2\\bin\\un-chemin-volontairement-tres-long-pour-verifier-la-mise-en-page-du-tableau\\mongod.exe", startedAt: null, network: false, http: false, owner: { kind: "service", name: "MongoDB", label: "MongoDB Server" } },
  ],
  terminals: [], clone: null, show: null, editors: ["code", "antigravity"],
  usage: empty ? null : { at: Date.now() - 12 * 60000, fiveHour: { used: 34, resets: Date.now() / 1000 + 7200 }, sevenDay: { used: 83, resets: Date.now() / 1000 + 3 * 86400 } },
  services: empty ? [] : [{ name: "com.docker.service", label: "Docker Desktop Service", state: "stopped" }, { name: "MongoDB", label: "MongoDB Server", state: "running" }],
  docker: empty ? { engine: "off", containers: [] } : { engine: "on", containers: [
    { id: "1", name: "redis-cache", image: "redis:7-alpine", running: true, status: "Up 42 minutes", ports: [6379], composeDir: null },
    { id: "2", name: "api-client-db-1", image: "postgres:17", running: false, status: "Exited (0) 2 days ago", ports: [], composeDir: "C:\\dev\\api-client" },
  ] },
};
const journal: Entry[] = [
  { at: Date.now() - 60000, action: "Lancer un projet", target: "boutique", ok: true, detail: "" },
  { at: Date.now() - 90000, action: "Démarrer le service", target: "MongoDB", ok: false, detail: "Autorisation Windows refusée : rien n'a été modifié." },
];
const out = ["\u001b[2m· pnpm run dev\u001b[0m", "", "> boutique@0.1.0 dev C:\\dev\\boutique", "> next dev", "", "\u001b[1m\u001b[35m▲ Next.js 16\u001b[0m", "- Local:   \u001b[36mhttp://localhost:\u001b[1m3000\u001b[22m/\u001b[0m", "- Expo:    exp://192.168.1.4:8081", "", "\u001b[32m✓\u001b[0m Ready in 412ms", "\u001b[33m⚠\u001b[0m Image « hero.jpg » sans dimensions", " GET / 200 in 38ms", " GET /panier 200 in 21ms", "<script>alert(1)</script>"];

const storage = {
  images: [
    { id: "sha256:" + "a1".repeat(32), name: "redis:7-alpine", size: "41.4MB", created: "3 weeks ago", used: true },
    { id: "sha256:" + "b2".repeat(32), name: "node:20", size: "1.1GB", created: "8 months ago", used: false },
    { id: "sha256:" + "c3".repeat(32), name: "Sans nom", size: "312MB", created: "5 months ago", used: false },
  ],
  volumes: [{ name: "api-client_pgdata", used: true }, { name: "ancien_mysql", used: false }],
};
const packages: Package[] = [
  { name: "next", range: "^15.1.0", dev: false, current: "15.1.0", latest: "16.2.1", risk: "critical" },
  { name: "react", range: "^19.3.0", dev: false, current: "19.3.0", latest: "19.3.1", risk: null },
  { name: "mongoose", range: "^9.0.0", dev: false, current: "9.0.0", latest: null, risk: null },
  { name: "typescript", range: "^6.0.0", dev: true, current: "6.0.0", latest: null, risk: null },
];
const forges: Record<string, ForgeState> = { github: { client: "", status: { kind: "disconnected", message: null } }, gitlab: { client: "", status: { kind: "disconnected", message: null } } };

const sessions: Session[] = empty ? [] : ([
  ["1", "Panier : garder les articles après connexion", "C:\\dev\\boutique", 4, null], ["2", "Passage à Next.js 16", "C:\\dev\\boutique", 300, 4242],
  ["3", "Corriger la pagination des articles du blog et ajouter les catégories manquantes", "C:\\dev\\blog", 2000, null], ["4", "Script de sauvegarde", "D:\\outils\\sauvegarde", 9000, null], ["5", "Ancien prototype", "C:\\vieux\\proto", 90000, null],
] as const).map(([id, title, dir, min, pid]) => ({ id, title, dir, exists: id !== "5", updated: Date.now() - min * 60000, pid }));
const sinks = new Map<number, (b: Uint8Array) => void>();
const say = (id: number, t: string) => sinks.get(id)?.(new TextEncoder().encode(t));
export function attach(id: number, onData: (b: Uint8Array) => void) {
  sinks.set(id, onData);
  say(id, "\u001b[38;2;215;119;87m ▐▛███▜▌\u001b[0m   \u001b[1mClaude Code\u001b[0m\r\n\u001b[38;2;215;119;87m▝▜█████▛▘\u001b[0m  \u001b[90mC:\\dev\\boutique\u001b[0m\r\n\r\n\u001b[32m●\u001b[0m Lecture de \u001b[1mpanier.ts\u001b[0m\r\n\u001b[31m- const total = 0\u001b[0m\r\n\u001b[34m+ const total = somme(articles)\u001b[0m\r\n\r\n> ");
}

let prefs: unknown = { clone: "auto", packages: "auto", gentle: false, notify: "always", close: "auto", opens: null };
let autostart = false;
export async function update(step: (n: number) => void) { for (const n of [10, 45, 80]) { step(n); await wait(400); } throw "Mise à jour refusée : sa signature n'est pas la bonne."; }

export async function answer(cmd: string, a: any): Promise<unknown> {
  await wait(40);
  const p = s.projects.find((x) => x.id === a.id);
  const phase = (x: Phase) => { if (p) p.phase = x; };
  switch (cmd) {
    case "snapshot": return structuredClone(s);
    case "link_choices": return [{ target: { kind: "default" }, label: "Navigateur par défaut", ready: true }, { target: { kind: "chrome" }, label: "Chrome", ready: true }, { target: { kind: "edge" }, label: "Edge", ready: true },
      { target: { kind: "avd", name: "Pixel_4" }, label: "Pixel 4", ready: false }, { target: { kind: "device", serial: "ABC1" }, label: "Pixel 8", ready: true }];
    case "open_link": await wait(a.target.kind === "avd" ? 1500 : 50); document.body.dataset.opened = `${document.body.dataset.opened ?? ""}${a.url} ${JSON.stringify(a.target)}\n`; return;
    case "claude_lost": if (new URLSearchParams(location.search).get("coupure") === "tard" && performance.now() < 7000) { if (performance.now() < 3000) throw "pas prêt"; return []; } return new URLSearchParams(location.search).has("coupure") ? sessions.slice(0, 1).concat(sessions[3]) : [];
    case "terminal_read": s.terminals.forEach((t) => { if (t.id === a.id) t.news = null; }); return;
    case "git_changes": return a.id !== "boutique" ? [] : [{ path: "src/panier.ts", from: null, state: "changed", secret: false }, { path: "src/composants/ligne-du-panier.tsx", from: null, state: "new", secret: false }, { path: ".env.local", from: null, state: "new", secret: true }, { path: "src/ancien.ts", from: null, state: "deleted", secret: false }];
    case "git_save": await wait(500); document.body.dataset.saved = JSON.stringify(a.paths); p!.git!.changed = 1; p!.git!.ahead++; return;
    case "git_sync": await wait(500); if (a.action === "push") p!.git!.ahead = 0; return;
    case "run_script": p!.tasks = [...p!.tasks.filter((t) => t.script !== a.script), { script: a.script, phase: { kind: "running" }, at: Date.now() }]; setTimeout(() => { p!.tasks.find((t) => t.script === a.script)!.phase = a.script === "test" ? { kind: "failed", message: "Échec, code 1" } : { kind: "stopped" }; }, 1200); return;
    case "clone_start": {
      const name = a.source.url?.split("/").pop() || a.source.repo.split("/").pop();
      if (a.source.url === "x") throw "Colle un lien qui commence par https://, comme https://github.com/nom/projet.";
      s.clone = { name, kind: "working", step: "Lecture du code par HoneyClone" };
      const verdict = (level: any, reasons: string[]) => ({ level, reasons, note: "", deep: false });
      setTimeout(() => { s.clone = name === "piege" ? { name, kind: "refused", verdict: verdict("caught", ["dépend de event-stream@3.3.6, un malware connu (MAL-2018-1 sur osv.dev)"]) } : name === "louche" ? { name, kind: "ask", verdict: verdict("suspect", ["nomme des endroits où navigateurs et portefeuilles gardent leurs secrets (config/index.js)", "appelle une adresse écrite dans le code : 203.0.113.9"]) } : { name, kind: "done", project: "blog", dir: `C:\\dev\\${name}`, verdict: verdict("clean", []) }; }, 1500);
      return true;
    }
    case "clone_decide": case "clone_cancel": s.clone = null; return;
    case "claude_sessions": return structuredClone(sessions);
    case "claude_account": return { installed: true, loggedIn: true, email: "awa@exemple.dev", plan: "pro" };
    case "claude_start": {
      const old = sessions.find((x) => x.id === a.start.session);
      const id = s.terminals.length + 1;
      s.terminals.push({ id, session: a.start.kind === "fork" ? null : old?.id ?? null, dir: old?.dir ?? "C:\\dev\\boutique", over: false, context: 34, news: id === 1 ? null : "ask" });
      return id;
    }
    case "terminal_write": document.body.dataset.typed = `${document.body.dataset.typed ?? ""}${a.data}`; say(a.id, a.data === "\r" ? "\r\n> " : a.data); return;
    case "terminal_close": s.terminals = s.terminals.filter((t) => t.id !== a.id); return;
    case "get_prefs": return structuredClone(prefs);
    case "set_prefs": prefs = a.prefs; document.body.dataset.prefs = JSON.stringify(prefs); return;
    case "system": return { autostart, honey: !new URLSearchParams(location.search).has("sans-honey") };
    case "set_autostart": autostart = a.on; return;
    case "update_check": return new URLSearchParams(location.search).has("maj") ? { version: "1.6.0", notes: "Page Paramètres.\nBarre latérale au choix." } : null;
    case "journal": return empty ? [] : journal;
    case "project_logs": return { run: 1, next: out.length, lines: a.id === "boutique" && !a.since ? out : [] };
    case "container_logs": return ["Ready to accept connections tcp"];
    case "review_project": return { fingerprint: "x", steps: [
      { title: "docker compose -f compose.yml up -d", body: "services:\n  db:\n    image: postgres:17\n    ports: [\"5432:5432\"]" },
      { title: "npm install", body: "Seulement si node_modules est absent. Les paquets peuvent exécuter leurs propres scripts." },
      { title: "npm run start:dev", body: "nest start --watch" }] };
    case "approve_project": p!.trusted = true; return;
    case "start_project":
      phase({ kind: "starting", step: "Démarrage des conteneurs Compose" });
      setTimeout(() => { phase({ kind: "running" }); p!.livePorts = [p!.expectedPort!]; }, 1500);
      return;
    case "stop_project": phase({ kind: "stopped" }); p!.livePorts = []; return;
    case "free_port": s.ports = s.ports.filter((r) => r.port !== a.port); s.projects.forEach((x) => { if (x.expectedPort === a.port) x.conflict = false; }); return;
    case "update_project": Object.assign(p!, a.settings); return;
    case "remove_project": s.projects = s.projects.filter((x) => x !== p); return;
    case "set_service": throw "Autorisation Windows refusée : rien n'a été modifié.";
    case "service_logs": return ["\u001b[2m2026-12-28 09:12:04\u001b[0m  Waiting for connections", "\u001b[2m2026-12-28 09:14:40\u001b[0m  \u001b[33mSlow query\u001b[0m"];
    case "docker_storage": return structuredClone(storage);
    case "docker_delete":
      s.docker.containers = s.docker.containers.filter((c) => c.name !== a.target);
      storage.images = storage.images.filter((i) => i.id !== a.target);
      storage.volumes = storage.volumes.filter((v) => v.name !== a.target);
      return;
    case "list_packages": return packages.map((x) => ({ ...x, latest: null, risk: null }));
    case "check_packages": await wait(300); return structuredClone(packages);
    case "search_packages": return [{ name: "zod", version: "4.3.0", description: "Validation de schémas pour TypeScript", publisher: "colinhacks", date: "" }, { name: "react", version: "19.3.1", description: "Interfaces", publisher: "fb", date: "" }];
    case "package_info": return { name: a.package, version: a.version, description: "Description du paquet telle que publiée par son auteur.", publisher: "vercel-release-bot", license: "MIT", homepage: "", size: 131000000, installScript: a.package === "next", deprecated: null };
    case "install_package": { await wait(400); const x = packages.find((k) => k.name === a.package); if (x) Object.assign(x, { current: a.version, latest: null, risk: null }); else packages.push({ name: a.package, range: a.version, dev: a.dev, current: a.version, latest: null, risk: null }); return; }
    case "remove_package": packages.splice(packages.findIndex((k) => k.name === a.package), 1); return;
    case "forge_status": return structuredClone(forges[a.forge]);
    case "forge_connect":
      forges[a.forge] = { client: a.client, status: { kind: "waiting", code: "WDJB-MJHT", url: "https://github.com/login/device" } };
      setTimeout(() => { if (forges[a.forge].status.kind === "waiting") forges[a.forge].status = { kind: "connected", login: "awa-dev" }; }, 2500);
      return;
    case "forge_cancel": case "forge_disconnect": forges[a.forge].status = { kind: "disconnected", message: null }; return;
    case "forge_repos": return [
      { name: "awa-dev/boutique", private: true, description: "Boutique en ligne", updated: new Date(Date.now() - 3 * 3600e3).toISOString(), url: "https://github.com/awa-dev/boutique" },
      { name: "awa-dev/blog", private: false, description: "", updated: new Date(Date.now() - 40 * 86400e3).toISOString(), url: "https://github.com/awa-dev/blog" }];
    case "forge_requests": return a.repo.endsWith("blog") ? [] : [
      { number: 42, title: "Panier : conserver les articles après connexion", author: "awa-dev", draft: false, updated: new Date(Date.now() - 7200e3).toISOString(), url: "https://github.com/", ci: "ok" },
      { number: 41, title: "Passage à Next.js 16", author: "kofi", draft: true, updated: new Date(Date.now() - 86400e3).toISOString(), url: "https://github.com/", ci: "failed" }];
    default: return null;
  }
}
