import { invoke, isTauri } from "@tauri-apps/api/core";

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
  docker: { engine: "absent" | "off" | "on"; containers: Container[] };
}

export interface Review {
  fingerprint: string;
  steps: { title: string; body: string }[];
}

export interface LogChunk {
  run: number;
  next: number;
  lines: string[];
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
  setService: (service: string, start: boolean) => call<void>("set_service", { service, start }),
  setContainer: (container: string, start: boolean) => call<void>("set_container", { container, start }),
  containerLogs: (container: string) => call<string[]>("container_logs", { container }),
  openDocker: () => call<void>("open_docker"),
  openPort: (port: number) => call<void>("open_port", { port }),
  openFolder: (id: string, editor: boolean) => call<void>("open_folder", { id, editor }),
  journal: () => call<Entry[]>("journal"),
};
