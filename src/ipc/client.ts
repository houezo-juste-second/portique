import { Channel, invoke, isTauri } from "@tauri-apps/api/core";

export type Phase =
  | { kind: "stopped" | "running" | "stopping" }
  | { kind: "starting"; step: string }
  | { kind: "failed"; message: string };

export type Owner =
  | { kind: "project"; id: string; name: string }
  | { kind: "container"; name: string }
  | { kind: "service"; name: string; label: string }
  | { kind: "app" | "docker" | "wsl" | "system" };

export interface PortRow {
  port: number;
  pid: number;
  process: string;
  path: string | null;
  startedAt: string | null;
  network: boolean;
  http: boolean;
  owner: Owner;
}

export interface Settings {
  name: string;
  script: string | null;
  port: number | null;
  services: string[];
  containers: string[];
  compose: boolean;
  openBrowser: boolean;
}

export interface Link {
  kind: "service" | "container" | "compose";
  name: string;
  state: string;
}

export interface Project extends Settings {
  id: string;
  dir: string;
  detected: {
    exists: boolean;
    pm: string;
    scripts: Record<string, string>;
    framework: string | null;
    composeFile: string | null;
    needsInstall: boolean;
  };
  phase: Phase;
  trusted: boolean;
  expectedPort: number | null;
  livePorts: number[];
  conflict: boolean;
  links: Link[];
  since: number | null;
}

export interface Service {
  name: string;
  label: string;
  state: "running" | "stopped" | "starting" | "stopping";
}

export interface Container {
  id: string;
  name: string;
  image: string;
  running: boolean;
  status: string;
  ports: number[];
  composeDir: string | null;
}

export interface Snapshot {
  projects: Project[];
  ports: PortRow[];
  services: Service[];
  docker: { engine: "absent" | "off" | "starting" | "on"; containers: Container[] };
  terminals: { id: number; session: string | null; dir: string; over: boolean; context: number | null }[];
  usage: Usage | null;
  editors: Exclude<Opener, "folder">[];
}

export type Opener = "folder" | "code" | "antigravity";

interface UsageWindow { used: number; resets: number }
export interface Usage { at: number; fiveHour: UsageWindow | null; sevenDay: UsageWindow | null }

export interface ClaudeAccount { installed: boolean; loggedIn: boolean; email: string; plan: string }

export interface Session {
  id: string;
  title: string;
  dir: string;
  exists: boolean;
  updated: number;
  pid: number | null;
}

export type Start = { kind: "new" } | { kind: "resume" | "fork" | "move"; session: string };
export type Place = { kind: "own" | "pick" } | { kind: "project"; id: string } | { kind: "session"; session: string };

export interface Review {
  fingerprint: string;
  steps: { title: string; body: string }[];
}

export interface LogChunk {
  run: number;
  next: number;
  lines: string[];
}

export interface Storage {
  images: { id: string; name: string; size: string; created: string; used: boolean }[];
  volumes: { name: string; used: boolean }[];
}

export interface Package {
  name: string;
  range: string;
  dev: boolean;
  current: string | null;
  latest: string | null;
  risk: string | null;
}

export interface Found { name: string; version: string; description: string; publisher: string; date: string }

export interface PackageInfo extends Omit<Found, "date"> {
  license: string;
  homepage: string;
  size: number;
  installScript: boolean;
  deprecated: string | null;
}

export type ForgeKind = "github" | "gitlab";

export interface ForgeState {
  client: string;
  status: { kind: "disconnected"; message: string | null } | { kind: "waiting"; code: string; url: string } | { kind: "connected"; login: string };
}

export interface Repo { name: string; private: boolean; description: string; updated: string; url: string }

export interface Request {
  number: number;
  title: string;
  author: string;
  draft: boolean;
  updated: string;
  url: string;
  ci: "ok" | "failed" | "running" | null;
}

export interface Entry {
  at: number;
  action: string;
  target: string;
  ok: boolean;
  detail: string;
}

/** Seul point d'appel du cœur. Hors de Tauri, en développement, un jeu de démonstration répond à sa place. */
async function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (import.meta.env.DEV && !isTauri()) return (await import("./demo")).answer(cmd, args) as T;
  return invoke<T>(cmd, args);
}

export const api = {
  snapshot: () => call<Snapshot>("snapshot"),
  addProject: () => call<string | null>("add_project"),
  updateProject: (id: string, settings: Settings) => call<void>("update_project", { id, settings }),
  removeProject: (id: string) => call<void>("remove_project", { id }),
  review: (id: string) => call<Review>("review_project", { id }),
  approve: (id: string, fingerprint: string) => call<void>("approve_project", { id, fingerprint }),
  start: (id: string) => call<void>("start_project", { id }),
  stop: (id: string) => call<void>("stop_project", { id }),
  logs: (id: string, run: number, since: number) => call<LogChunk>("project_logs", { id, run, since }),
  freePort: (r: PortRow) => call<void>("free_port", { port: r.port, pid: r.pid, startedAt: r.startedAt ?? "" }),
  setService: (service: string, action: "start" | "stop" | "restart") => call<void>("set_service", { service, action }),
  setContainer: (container: string, start: boolean) => call<void>("set_container", { container, start }),
  containerLogs: (container: string) => call<string[]>("container_logs", { container }),
  openDocker: () => call<void>("open_docker"),
  openPort: (port: number) => call<void>("open_port", { port }),
  openFolder: (id: string, opener: Opener) => call<void>("open_folder", { id, opener }),
  sessions: () => call<Session[]>("claude_sessions"),
  account: (fresh: boolean) => call<ClaudeAccount>("claude_account", { fresh }),
  startClaude: (start: Start, place: Place, cols: number, rows: number) => call<number | null>("claude_start", { start, place, cols, rows }),
  openSessionFolder: (session: string, opener: Opener) => call<void>("open_session_folder", { session, opener }),
  attach: async (id: number, onData: (b: Uint8Array) => void) => {
    if (import.meta.env.DEV && !isTauri()) return (await import("./demo")).attach(id, onData);
    const output = new Channel<ArrayBuffer>((b) => onData(new Uint8Array(b)));
    return invoke<void>("terminal_attach", { id, output });
  },
  write: (id: number, data: string) => call<void>("terminal_write", { id, data }),
  resize: (id: number, cols: number, rows: number) => call<void>("terminal_resize", { id, cols, rows }),
  closeTerminal: (id: number) => call<void>("terminal_close", { id }),
  serviceLogs: (service: string) => call<string[]>("service_logs", { service }),
  dockerStorage: () => call<Storage>("docker_storage"),
  dockerDelete: (kind: string, target: string, label: string) => call<void>("docker_delete", { kind, target, label }),
  listPackages: (id: string) => call<Package[]>("list_packages", { id }),
  checkPackages: (id: string) => call<Package[]>("check_packages", { id }),
  searchPackages: (query: string) => call<Found[]>("search_packages", { query }),
  packageInfo: (name: string, version: string) => call<PackageInfo>("package_info", { package: name, version }),
  installPackage: (id: string, name: string, version: string, dev: boolean) => call<void>("install_package", { id, package: name, version, dev }),
  removePackage: (id: string, name: string) => call<void>("remove_package", { id, package: name }),
  forgeStatus: (forge: ForgeKind) => call<ForgeState>("forge_status", { forge }),
  forgeConnect: (forge: ForgeKind, client: string) => call<unknown>("forge_connect", { forge, client }),
  forgeCancel: (forge: ForgeKind) => call<void>("forge_cancel", { forge }),
  forgeDisconnect: (forge: ForgeKind) => call<void>("forge_disconnect", { forge }),
  forgeRepos: (forge: ForgeKind) => call<Repo[]>("forge_repos", { forge }),
  forgeRequests: (forge: ForgeKind, repo: string) => call<Request[]>("forge_requests", { forge, repo }),
  forgeClone: (forge: ForgeKind, repo: string) => call<string | null>("forge_clone", { forge, repo }),
  openPage: (url: string) => call<void>("open_page", { url }),
  journal: () => call<Entry[]>("journal"),
};
