import { useState } from "react";
import type { Actions } from "../App";
import { api, type PortRow, type Service } from "../ipc/client";
import { Empty, LogsModal } from "../ui";

const LABEL = { running: "En marche", stopped: "Arrêté", starting: "Démarre", stopping: "S'arrête" };

export function ServicesView({ services, ports, actions }: { services: Service[]; ports: PortRow[]; actions: Actions }) {
  const [busy, setBusy] = useState<string | null>(null);
  const [logs, setLogs] = useState<Service | null>(null);
  const set = async (s: Service, action: "start" | "stop" | "restart") => {
    setBusy(s.name);
    await actions.run(() => api.setService(s.name, action));
    setBusy(null);
  };
  return (
    <section className="page">
      <header><h1>Services de développement</h1></header>
      {!services.length ? <Empty title="Aucun service trouvé"><p>Portique reconnaît PostgreSQL, MongoDB, MySQL, MariaDB, Redis, Memurai, SQL Server, RabbitMQ, Elasticsearch et nginx installés comme services Windows.</p></Empty> : (
        <>
          <p className="note">Windows demande ton autorisation à chaque démarrage, redémarrage ou arrêt.</p>
          <table>
            <thead><tr><th>Service</th><th>État</th><th>Port</th><th><span className="sr">Actions</span></th></tr></thead>
            <tbody>
              {services.map((s) => {
                const port = ports.find((r) => r.owner.kind === "service" && r.owner.name === s.name)?.port;
                const up = s.state === "running";
                const locked = busy !== null || s.state === "starting" || s.state === "stopping";
                return (
                  <tr key={s.name}>
                    <td><strong>{s.label}</strong><small>{s.name}</small></td>
                    <td><span className="state" data-state={s.state}>{LABEL[s.state]}</span></td>
                    <td className="num">{port ?? ""}</td>
                    <td className="acts">
                      {s.name !== "com.docker.service" && <button className="btn" onClick={() => setLogs(s)}>Journaux</button>}
                      {up && <button className="btn" disabled={locked} onClick={() => set(s, "restart")}>Redémarrer</button>}
                      <button className={`btn ${up ? "" : "go"}`} disabled={locked} onClick={() => set(s, up ? "stop" : "start")}>{busy === s.name ? "En cours…" : up ? "Arrêter" : "Démarrer"}</button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </>
      )}
      {logs && <LogsModal name={logs.label} load={() => api.serviceLogs(logs.name)} empty="Ce journal est vide." onClose={() => setLogs(null)} />}
    </section>
  );
}
