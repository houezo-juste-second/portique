import { useEffect, useState } from "react";
import type { Actions } from "../App";
import { api, type Container, type Snapshot } from "../ipc/client";
import { Empty, Modal, Output } from "../ui";

function Logs({ name, onClose }: { name: string; onClose: () => void }) {
  const [lines, setLines] = useState<string[] | null>(null);
  useEffect(() => { api.containerLogs(name).then(setLines, (e) => setLines([String(e)])); }, [name]);
  return (
    <Modal title={`Journaux de ${name}`} onClose={onClose} className="wide">
      <h2>Journaux de {name}</h2>
      <Output lines={lines ?? []} empty={lines ? "Ce conteneur n'a rien écrit." : "Lecture…"} />
      <footer><button className="btn" onClick={onClose}>Fermer</button></footer>
    </Modal>
  );
}

export function DockerView({ docker, actions }: { docker: Snapshot["docker"]; actions: Actions }) {
  const [logs, setLogs] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [opening, setOpening] = useState(false);
  const set = async (c: Container) => {
    setBusy(c.name);
    await actions.run(() => api.setContainer(c.name, !c.running));
    setBusy(null);
  };
  if (docker.engine === "absent") return <Empty title="Docker n'est pas installé"><p>Portique fonctionne sans. Installe Docker Desktop pour gérer tes conteneurs ici.</p></Empty>;
  if (docker.engine === "off") {
    return (
      <Empty title="Docker est éteint">
        <p>{opening ? "Docker Desktop s'ouvre. Compte une minute environ, la liste apparaîtra ici." : "Portique l'ouvre aussi de lui-même quand un projet en a besoin."}</p>
        <button className="btn go" disabled={opening} onClick={async () => setOpening(await actions.run(api.openDocker))}>Ouvrir Docker Desktop</button>
      </Empty>
    );
  }
  return (
    <section className="page">
      <header><h1>Conteneurs</h1></header>
      {!docker.containers.length ? <Empty title="Aucun conteneur"><p>Lance un projet avec Docker Compose, ses conteneurs apparaîtront ici.</p></Empty> : (
        <table>
          <thead><tr><th>Conteneur</th><th>État</th><th>Port</th><th><span className="sr">Actions</span></th></tr></thead>
          <tbody>
            {docker.containers.map((c) => (
              <tr key={c.id}>
                <td><strong>{c.name}</strong><small>{c.image}</small></td>
                <td><span className="state" data-state={c.running ? "running" : "stopped"}>{c.running ? "En marche" : "Arrêté"}</span><small>{c.status}</small></td>
                <td className="num">{c.ports.join(", ")}</td>
                <td className="acts">
                  <button className="btn" onClick={() => setLogs(c.name)}>Journaux</button>
                  <button className={`btn ${c.running ? "" : "go"}`} disabled={busy !== null} onClick={() => set(c)}>{busy === c.name ? "En cours…" : c.running ? "Arrêter" : "Démarrer"}</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {logs && <Logs name={logs} onClose={() => setLogs(null)} />}
    </section>
  );
}
