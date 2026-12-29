// Données de démonstration : servent à travailler l'interface dans un navigateur, absentes de l'application construite.
import type { Entry, ForgeState, Package, Phase, Project, Snapshot, Session } from "./client";

const empty = new URLSearchParams(location.search).has("vide");
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const project = (id: string, over: Partial<Project>): Project => ({
  id, dir: `C:\\dev\\${id}`, name: id, script: "dev", port: null, services: [], containers: [], compose: false, openBrowser: true,
  detected: { exists: true, pm: "pnpm", scripts: { dev: "next dev", build: "next build", test: "vitest" }, framework: "Next.js", composeFile: null, needsInstall: false },
  phase: { kind: "stopped" }, trusted: true, expectedPort: 3000, livePorts: [], conflict: false, links: [], since: null, ...over,
});

const s: Snapshot = {
  projects: empty ? [] : [
    project("boutique", { phase: { kind: "running" }, livePorts: [3000], since: Date.now() - 42 * 60000, services: ["MongoDB"],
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
  terminals: [], editors: ["code", "antigravity"],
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
const out = ["\u001b[2m· pnpm run dev\u001b[0m", "", "> boutique@0.1.0 dev C:\\dev\\boutique", "> next dev", "", "\u001b[1m\u001b[35m▲ Next.js 16\u001b[0m", "- Local:   \u001b[36mhttp://localhost:3000\u001b[0m", "", "\u001b[32m✓\u001b[0m Ready in 412ms", "\u001b[33m⚠\u001b[0m Image « hero.jpg » sans dimensions", " GET / 200 in 38ms", " GET /panier 200 in 21ms", "<script>alert(1)</script>"];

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

export async function answer(cmd: string, a: any): Promise<unknown> {
  await wait(40);
  const p = s.projects.find((x) => x.id === a.id);
  const phase = (x: Phase) => { if (p) p.phase = x; };
  switch (cmd) {
    case "snapshot": return structuredClone(s);
    case "claude_sessions": return structuredClone(sessions);
    case "claude_account": return { installed: true, loggedIn: true, email: "awa@exemple.dev", plan: "pro" };
    case "claude_start": {
      const old = sessions.find((x) => x.id === a.start.session);
      const id = s.terminals.length + 1;
      s.terminals.push({ id, session: a.start.kind === "fork" ? null : old?.id ?? null, dir: old?.dir ?? "C:\\dev\\boutique", over: false, context: 34 });
      return id;
    }
    case "terminal_write": say(a.id, a.data === "\r" ? "\r\n> " : a.data); return;
    case "terminal_close": s.terminals = s.terminals.filter((t) => t.id !== a.id); return;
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
