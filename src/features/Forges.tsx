import { useCallback, useEffect, useState } from "react";
import type { Actions } from "../App";
import { api, type ForgeKind, type ForgeState, type Repo, type Request } from "../ipc/client";
import { Confirm, Empty } from "../ui";

const NAME = { github: "GitHub", gitlab: "GitLab" };
const CREATE = { github: "https://github.com/settings/apps/new", gitlab: "https://gitlab.com/-/user_settings/applications" };
const REVOKE = { github: "https://github.com/settings/apps/authorizations", gitlab: "https://gitlab.com/-/user_settings/applications" };
const CI = { ok: "Tests réussis", failed: "Tests en échec", running: "Tests en cours" };
const STATE = { ok: "running", failed: "failed", running: "starting" };

const rtf = new Intl.RelativeTimeFormat("fr", { numeric: "auto" });
function ago(iso: string) {
  const s = (Date.parse(iso) - Date.now()) / 1000;
  if (Number.isNaN(s)) return "";
  for (const [u, n] of [["year", 31536000], ["month", 2592000], ["day", 86400], ["hour", 3600], ["minute", 60]] as const) if (Math.abs(s) >= n) return rtf.format(Math.trunc(s / n), u);
  return "à l'instant";
}

function Steps({ kind, open }: { kind: ForgeKind; open: (u: string) => void }) {
  return (
    <ol className="howto">
      <li><button type="button" className="link" onClick={() => open(CREATE[kind])}>Ouvre la page de création</button> sur {NAME[kind]}.</li>
      {kind === "github" ? <>
        <li>Donne un nom et une adresse (celle de ton profil convient), puis coche <b>Enable Device Flow</b> et décoche <b>Active</b> sous Webhook.</li>
        <li>Dans Repository permissions, mets <b>Actions</b>, <b>Contents</b> et <b>Pull requests</b> sur <b>Read-only</b>.</li>
        <li>Crée l'application, puis choisis <b>Install App</b> pour lui ouvrir tes dépôts privés.</li>
        <li>Copie son <b>Client ID</b> ici. Aucun secret n'est nécessaire.</li>
      </> : <>
        <li>Donne un nom, et http://localhost comme <b>Redirect URI</b>. Si la case <b>Confidential</b> est proposée, décoche-la.</li>
        <li>Coche <b>read_user</b>, <b>read_api</b> et <b>read_repository</b>, puis enregistre.</li>
        <li>Copie l'<b>Application ID</b> ici. Le secret n'est pas nécessaire.</li>
      </>}
    </ol>
  );
}

function Connect({ kind, state, onChange, actions }: { kind: ForgeKind; state: ForgeState; onChange: () => void; actions: Actions }) {
  const [client, setClient] = useState(state.client);
  const [busy, setBusy] = useState(false);
  const open = (u: string) => { actions.run(() => api.openPage(u)); };
  const s = state.status;
  if (s.kind === "waiting") {
    return (
      <div className="empty">
        <h2>Entre ce code sur {NAME[kind]}</h2>
        <output className="code">{s.code}</output>
        <p>Portique attend ta validation. La page s'ouvre dans ton navigateur et le code est copié.</p>
        <div className="row">
          <button className="btn go" onClick={async () => { await navigator.clipboard?.writeText(s.code).catch(() => {}); open(s.url); }}>Copier et ouvrir la page</button>
          <button className="btn" onClick={async () => { await actions.run(() => api.forgeCancel(kind)); onChange(); }}>Annuler</button>
        </div>
      </div>
    );
  }
  return (
    <form className="empty" onSubmit={async (e) => { e.preventDefault(); setBusy(true); await actions.run(() => api.forgeConnect(kind, client)); setBusy(false); onChange(); }}>
      <h2>Connecter {NAME[kind]}</h2>
      {s.kind === "disconnected" && s.message && <p className="bad" role="alert">{s.message}</p>}
      <p>Portique lit tes dépôts sans jamais voir ton mot de passe. Il lui faut une application à ton nom, à créer une seule fois.</p>
      {!state.client && <Steps kind={kind} open={open} />}
      <label>{kind === "github" ? "Client ID" : "Application ID"}<input value={client} spellCheck={false} autoComplete="off" onChange={(e) => setClient(e.target.value)} /></label>
      <button className="btn go" disabled={busy || client.trim().length < 8}>{busy ? "Demande du code…" : "Se connecter"}</button>
      {state.client && <details><summary>Comment créer l'application</summary><Steps kind={kind} open={open} /></details>}
    </form>
  );
}

function Requests({ kind, repo, open }: { kind: ForgeKind; repo: string; open: (u: string) => void }) {
  const [list, setList] = useState<Request[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => { api.forgeRequests(kind, repo).then(setList, (e) => setError(String(e))); }, [kind, repo]);
  if (error) return <p className="bad">{error}</p>;
  if (!list) return <p>Lecture…</p>;
  if (!list.length) return <p>Aucune demande de fusion ouverte.</p>;
  return (
    <ul className="requests">
      {list.map((r) => (
        <li key={r.number}>
          <button className="link" onClick={() => open(r.url)}>{r.title}</button>
          {r.ci && <span className="state" data-state={STATE[r.ci]}>{CI[r.ci]}</span>}
          <small>{kind === "github" ? "#" : "!"}{r.number} par {r.author}, {ago(r.updated)}{r.draft ? ", brouillon" : ""}</small>
        </li>
      ))}
    </ul>
  );
}

function Repos({ kind, login, onChange, actions }: { kind: ForgeKind; login: string; onChange: () => void; actions: Actions }) {
  const [list, setList] = useState<Repo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [cloning, setCloning] = useState<string | null>(null);
  const [leave, setLeave] = useState(false);
  const load = useCallback(() => {
    setError(null);
    api.forgeRepos(kind).then(setList, (e) => { setError(String(e)); onChange(); });
  }, [kind, onChange]);
  useEffect(load, [load]);
  const page = (u: string) => { actions.run(() => api.openPage(u)); };
  const clone = async (r: Repo) => {
    setCloning(r.name);
    await actions.run(async () => { const id = await api.forgeClone(kind, r.name); if (id) actions.select(id, "settings"); });
    setCloning(null);
  };
  const shown = list?.filter((r) => `${r.name} ${r.description}`.toLowerCase().includes(q.trim().toLowerCase()));
  return (
    <>
      <div className="find">
        <input type="search" aria-label="Filtrer les dépôts" placeholder="Filtrer les dépôts" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="btn" onClick={load}>Actualiser</button>
        <button className="btn" onClick={() => setLeave(true)}>Déconnecter {login}</button>
      </div>
      {error ? <p className="bad" role="alert">{error}</p> : !shown ? <p className="note">Lecture de tes dépôts…</p> : !shown.length ? (
        <Empty title="Aucun dépôt"><p>{q ? "Aucun nom ne correspond à ce filtre." : kind === "github" ? "Pour voir tes dépôts privés, installe ton application sur ton compte GitHub (Install App)." : "Ce compte n'est membre d'aucun projet."}</p></Empty>
      ) : (
        <table>
          <thead><tr><th>Dépôt</th><th>Accès</th><th>Activité</th><th><span className="sr">Actions</span></th></tr></thead>
          <tbody>
            {shown.map((r) => (
              <tr key={r.name}>
                <td><button className="link strong" onClick={() => page(r.url)}>{r.name}</button>{r.description && <small>{r.description}</small>}{open === r.name && <Requests kind={kind} repo={r.name} open={page} />}</td>
                <td className="nowrap">{r.private ? "Privé" : "Public"}</td>
                <td className="nowrap">{ago(r.updated)}</td>
                <td className="acts">
                  <button className="btn" aria-expanded={open === r.name} onClick={() => setOpen(open === r.name ? null : r.name)}>Demandes</button>
                  <button className="btn" disabled={cloning !== null} onClick={() => clone(r)}>{cloning === r.name ? "Clonage…" : "Cloner"}</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {leave && (
        <Confirm title={`Déconnecter ${NAME[kind]} ?`} action="Déconnecter" onClose={() => setLeave(false)} onConfirm={async () => { setLeave(false); await actions.run(async () => { await api.forgeDisconnect(kind); await api.openPage(REVOKE[kind]); }); onChange(); }}>
          <p>La connexion est effacée de cette machine. La page des autorisations de {NAME[kind]} s'ouvre ensuite pour que tu puisses retirer l'accès de ton côté.</p>
        </Confirm>
      )}
    </>
  );
}

export function ForgesView({ actions }: { actions: Actions }) {
  const [kind, setKind] = useState<ForgeKind>("github");
  const [state, setState] = useState<ForgeState | null>(null);
  const load = useCallback(() => { api.forgeStatus(kind).then(setState, () => {}); }, [kind]);
  useEffect(() => { setState(null); load(); }, [load]);
  const waiting = state?.status.kind === "waiting";
  useEffect(() => {
    if (!waiting) return;
    const t = setInterval(load, 1500);
    return () => clearInterval(t);
  }, [waiting, load]);
  return (
    <section className="page">
      <header>
        <h1>Dépôts</h1>
        <div className="tabs">{(["github", "gitlab"] as const).map((k) => <button key={k} aria-pressed={kind === k} onClick={() => setKind(k)}>{NAME[k]}</button>)}</div>
      </header>
      {state && (state.status.kind === "connected"
        ? <Repos key={kind} kind={kind} login={state.status.login} onChange={load} actions={actions} />
        : <Connect key={kind} kind={kind} state={state} onChange={load} actions={actions} />)}
    </section>
  );
}
