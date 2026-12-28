import { useEffect, useState } from "react";
import { api, type Entry } from "../ipc/client";
import { Empty } from "../ui";

const date = new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", second: "2-digit" });

export function JournalView() {
  const [list, setList] = useState<Entry[] | null>(null);
  useEffect(() => { api.journal().then(setList, () => setList([])); }, []);
  if (!list) return null;
  if (!list.length) return <Empty title="Rien à signaler"><p>Chaque action faite depuis Portique est notée ici pendant 90 jours, sur cette machine seulement.</p></Empty>;
  return (
    <section className="page">
      <header><h1>Actions des 90 derniers jours</h1></header>
      <table>
        <thead><tr><th>Date</th><th>Action</th><th>Cible</th><th>Résultat</th></tr></thead>
        <tbody>
          {list.map((e, i) => (
            <tr key={i}><td>{date.format(e.at)}</td><td>{e.action}</td><td>{e.target}</td><td className={e.ok ? "" : "bad"}>{e.ok ? "Fait" : e.detail}</td></tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
