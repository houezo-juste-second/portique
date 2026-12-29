import { useState } from "react";
import type { Actions } from "../App";
import type { PortRow } from "../ipc/client";
import { Empty } from "../ui";
import { canFree, ownerText } from "./Dialogs";
import { OpenButton } from "./Links";

export function PortsView({ rows, actions }: { rows: PortRow[]; actions: Actions }) {
  const [all, setAll] = useState(false);
  const mine = rows.filter((r) => r.owner.kind !== "system");
  const shown = all ? rows : mine;
  const hidden = rows.length - mine.length;
  return (
    <section className="page">
      <header>
        <h1>Ports ouverts</h1>
        {hidden > 0 && <label className="check"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /><span>Montrer les {hidden} ports de Windows</span></label>}
      </header>
      {!shown.length ? <Empty title="Aucun port de développement ouvert"><p>Les serveurs, bases et conteneurs qui écoutent sur un port apparaîtront ici.</p></Empty> : (
        <table>
          <thead><tr><th>Port</th><th>Occupé par</th><th>Visible depuis</th><th><span className="sr">Actions</span></th></tr></thead>
          <tbody>
            {shown.map((r) => (
              <tr key={`${r.port}-${r.pid}`}>
                <td className="num">{r.port}</td>
                <td><strong>{ownerText(r.owner, r.process)}</strong><small title={r.path ?? undefined}>{r.path ?? r.process}, processus {r.pid}</small></td>
                <td className="nowrap">{r.network ? <span className="open" title="Ce programme écoute sur toutes les interfaces. Le pare-feu de Windows peut encore le bloquer.">Le réseau</span> : "Cette machine"}</td>
                <td className="acts">
                  {r.http && <OpenButton url={`http://localhost:${r.port}`} project={r.owner.kind === "project" ? r.owner.id : undefined} />}
                  {canFree(r.owner) && <button className="btn" onClick={() => actions.free(r)}>Libérer</button>}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}
