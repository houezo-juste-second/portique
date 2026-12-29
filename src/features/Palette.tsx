import { useEffect, useMemo, useState } from "react";
import type { Actions, View } from "../App";
import { api, type Session, type Snapshot } from "../ipc/client";
import { Modal } from "../ui";
import { canFree, ownerText } from "./Dialogs";
import { openLink } from "./Links";

interface Item { id?: string; label: string; hint: string; go: () => void }

const plain = (s: string) => s.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");

function build(s: Snapshot, a: Actions): Item[] {
  const items: Item[] = [];
  for (const p of s.projects) {
    const up = p.phase.kind === "running" || p.phase.kind === "starting";
    items.push({ label: `${up ? "Arrêter" : "Lancer"} ${p.name}`, hint: "Projet", go: () => (up ? a.stop(p) : a.launch(p)) });
    if (p.livePorts[0]) items.push({ label: `Ouvrir le site de ${p.name}`, hint: String(p.livePorts[0]), go: () => openLink(`http://localhost:${p.livePorts[0]}`, p.id) });
    for (const e of s.editors) items.push({ label: `Ouvrir ${p.name} dans ${e === "code" ? "VS Code" : "Antigravity"}`, hint: "Projet", go: () => { a.run(() => api.openFolder(p.id, e)); } });
    items.push({ label: `Sessions Claude de ${p.name}`, hint: "Claude", go: () => a.claude(p) });
    if (p.git) items.push({ label: `Enregistrer ou envoyer ${p.name}`, hint: "Git", go: () => a.select(p.id, "git") });
    items.push({ label: `Régler ${p.name}`, hint: "Projet", go: () => a.select(p.id, "settings") });
  }
  for (const r of s.ports) if (canFree(r.owner)) items.push({ label: `Libérer le port ${r.port}`, hint: ownerText(r.owner, r.process), go: () => a.free(r) });
  for (const x of s.services) {
    const service = (label: string, action: "start" | "stop" | "restart") => items.push({ label: `${label} ${x.label}`, hint: "Service", go: () => { a.run(() => api.setService(x.name, action)); } });
    if (x.state === "running") {
      service("Arrêter", "stop");
      service("Redémarrer", "restart");
    } else service("Démarrer", "start");
  }
  for (const c of s.docker.containers) items.push({ label: `${c.running ? "Arrêter" : "Démarrer"} ${c.name}`, hint: "Conteneur", go: () => { a.run(() => api.setContainer(c.name, !c.running)); } });
  items.push({ label: "Ajouter un projet", hint: "", go: a.add }, { label: "Cloner un dépôt", hint: "", go: () => a.clone({ kind: "link", url: "" }) });
  for (const [v, l] of [["projects", "les projets"], ["claude", "les sessions Claude"], ["ports", "les ports"], ["services", "les services"], ["docker", "Docker"], ["packages", "les paquets"], ["forges", "les dépôts GitHub et GitLab"], ["journal", "le journal"], ["settings", "les paramètres"]] as [View, string][])
    items.push({ label: `Voir ${l}`, hint: "", go: () => a.go(v) });
  return items;
}

export function Palette({ snap, actions, resume, onClose }: { snap: Snapshot; actions: Actions; resume: (s: Session) => void; onClose: () => void }) {
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  // Liste figée à l'ouverture : elle ne bouge pas sous les doigts pendant la frappe.
  const fixed = useMemo(() => build(snap, actions), []);
  const [talks, setTalks] = useState<Item[]>([]);
  // Ajoutées à la fin, les plus récentes d'abord : le reste ne bouge pas quand elles arrivent.
  useEffect(() => {
    api.sessions().then((all) => setTalks(all.filter((s) => s.exists && (!s.pid || snap.terminals.some((t) => t.session === s.id && !t.over)))
      .map((s) => ({ id: s.id, label: `Continuer « ${s.title} »`, hint: s.dir.split(/[\\/]/).pop() ?? "", go: () => resume(s) }))), () => {});
  }, []);
  const items = [...fixed, ...talks];
  const words = plain(q).split(/\s+/).filter(Boolean);
  const found = items.filter((i) => words.every((w) => plain(`${i.label} ${i.hint}`).includes(w))).slice(0, 9);
  const pick = (i?: Item) => { if (i) { onClose(); i.go(); } };
  return (
    <Modal title="Rechercher une action" onClose={onClose} className="palette">
      <input autoFocus role="combobox" aria-expanded="true" aria-controls="found" aria-activedescendant={found[at] ? `f${at}` : undefined} aria-label="Rechercher une action"
        placeholder="Nom d'un projet, numéro de port, session Claude…" value={q} onChange={(e) => { setQ(e.target.value); setAt(0); }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") { e.preventDefault(); setAt((at + 1) % Math.max(found.length, 1)); }
          if (e.key === "ArrowUp") { e.preventDefault(); setAt((at - 1 + found.length) % Math.max(found.length, 1)); }
          if (e.key === "Enter") { e.preventDefault(); pick(found[at]); }
        }} />
      <ul id="found" role="listbox" aria-label="Actions">
        {found.map((i, n) => <li key={i.id ?? i.label + i.hint} id={`f${n}`} role="option" aria-selected={n === at} onMouseMove={() => setAt(n)} onClick={() => pick(i)}><span>{i.label}</span><small>{i.hint}</small></li>)}
      </ul>
      {!found.length && <p>Aucune action ne correspond à « {q} ».</p>}
    </Modal>
  );
}
