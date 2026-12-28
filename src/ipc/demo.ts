// Données de démonstration : servent à travailler l'interface dans un navigateur, absentes de l'application construite.
import type { Entry, Phase, Project, Snapshot } from "./client";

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

export async function answer(cmd: string, a: any): Promise<unknown> {
  await wait(40);
  const p = s.projects.find((x) => x.id === a.id);
  const phase = (x: Phase) => { if (p) p.phase = x; };
  switch (cmd) {
    case "snapshot": return structuredClone(s);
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
    default: return null;
  }
}
