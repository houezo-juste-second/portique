import { useEffect, useState } from "react";
import { LOOK, TABS, VIEWS, type Look, type Tab, type View } from "../App";
import type { Sea } from "../sea";
import { api, type Level, type LinkChoice, type Prefs, type System } from "../ipc/client";
import { Icon } from "../ui";
import { defaultLink, setDefaultLink } from "./Links";

function Choice<T extends string>({ label, hint, value, options, onChange }: { label: string; hint?: string; value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <label className="setting"><span>{label}{hint && <small>{hint}</small>}</span>
      <select value={value} onChange={(e) => onChange(e.target.value as T)}>{options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>
    </label>
  );
}

function Switch({ label, hint, value, onChange }: { label: string; hint?: string; value: boolean; onChange: (v: boolean) => void }) {
  return <label className="setting"><span>{label}{hint && <small>{hint}</small>}</span><input type="checkbox" role="switch" checked={value} onChange={(e) => onChange(e.target.checked)} /></label>;
}

function Slide({ label, ends, ...p }: { label: string; ends: [string, string]; min: number; max: number; value: number; text: string; onChange: (v: number) => void }) {
  return (
    <label className="setting"><span>{label}</span>
      <span className="slide"><input type="range" min={p.min} max={p.max} value={p.value} aria-valuetext={p.text} onChange={(e) => p.onChange(Number(e.target.value))} /><span className="ends"><small>{ends[0]}</small><small>{ends[1]}</small></span></span>
    </label>
  );
}

const LEVELS: [Level, string][] = [["auto", "Automatique"], ["ask", "Demander à chaque fois"], ["off", "Désactivé"]];

export function SettingsView({ look, setLook, prefs, setPrefs, check }: {
  look: Look; setLook: (l: Look) => void; prefs: Prefs; setPrefs: (p: Prefs) => Promise<unknown>; check: () => Promise<unknown>;
}) {
  const [sys, setSys] = useState<System | null>(null);
  const [links, setLinks] = useState<LinkChoice[]>([]);
  const [link, setLink] = useState(() => JSON.stringify(defaultLink().target));
  const [said, setSaid] = useState("");
  const [tried, setTried] = useState("");
  const [sure, setSure] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.system().then(setSys, () => {});
    // Un émulateur ou un téléphone se choisit par projet : il peut manquer demain.
    api.linkChoices().then((l) => setLinks(l.filter((c) => c.target.kind !== "avd" && c.target.kind !== "device")), () => {});
  }, []);
  const save = (p: Partial<Prefs>) => { setError(null); setPrefs({ ...prefs, ...p }).catch((e) => setError(String(e))); };
  const move = (v: View, by: number) => {
    const order = [...look.order];
    const i = order.indexOf(v);
    [order[i], order[i + by]] = [order[i + by], order[i]];
    setLook({ ...look, order });
  };
  const show = (v: View, on: boolean) => setLook({ ...look, hidden: on ? look.hidden.filter((x) => x !== v) : [...look.hidden, v] });
  const name = (v: View) => VIEWS.find((x) => x[0] === v)![1];
  const ask = async () => {
    setSaid("Recherche…");
    try { setSaid((await check()) ? "" : "Portique est à jour."); } catch (e) { setSaid(String(e)); }
  };
  const auto = async (on: boolean) => { setError(null); try { await api.setAutostart(on); setSys(await api.system()); } catch (e) { setError(String(e)); } };
  const reset = () => { setLook(LOOK); setDefaultLink(null); setLink(JSON.stringify(defaultLink().target)); save({ clone: "auto", packages: "auto", gentle: false, notify: "always", close: "auto", opens: null }); setSure(false); };

  return (
    <section className="page prefs">
      <header><h1>Paramètres</h1></header>
      {error && <p className="bad" role="alert">{error}</p>}

      <div className="groups">
      <section>
      <h2>Affichage</h2>
      <Slide label="Décor" ends={["Discret", "Très visible"]} min={0} max={23} value={95 - look.veil} text={`Voile à ${look.veil} %`} onChange={(v) => setLook({ ...look, veil: 95 - v })} />
      <Choice<Sea> label="Mouvement de l'eau" hint="S'arrête dès que tu passes à une autre fenêtre." value={look.sea} options={[["anime", "Animé"], ["lent", "Très lent"], ["fixe", "Fixe"]]} onChange={(sea) => setLook({ ...look, sea })} />
      <Slide label="Texte du terminal" ends={["Petit", "Grand"]} min={12} max={20} value={look.size} text={`${look.size} pixels`} onChange={(size) => setLook({ ...look, size })} />
      <Switch label="Consommation de Claude" hint="En bas de la barre latérale" value={look.usage} onChange={(usage) => setLook({ ...look, usage })} />
      <div className="setting top"><span>Barre latérale<small>Une page masquée reste accessible avec Ctrl+K.</small></span>
        <ul className="order">
          {look.order.map((v, i) => (
            <li key={v}>
              <label className="check"><input type="checkbox" checked={!look.hidden.includes(v)} disabled={v === "projects"} onChange={(e) => show(v, e.target.checked)} /><span>{name(v)}</span></label>
              <button className="quiet" aria-label={`Monter ${name(v)}`} title="Monter" disabled={i === 0} onClick={() => move(v, -1)}><Icon name="up" /></button>
              <button className="quiet" aria-label={`Descendre ${name(v)}`} title="Descendre" disabled={i === look.order.length - 1} onClick={() => move(v, 1)}><Icon name="down" /></button>
            </li>
          ))}
        </ul>
      </div>
      </section>
      <section>
      <h2>Démarrage</h2>
      <Switch label="Ouvrir avec Windows" hint="Portique démarre rangé près de l'horloge." value={sys?.autostart ?? false} onChange={auto} />
      <Choice<Look["reopen"]> label="Sessions Claude restées ouvertes" hint="Quand Portique s'est arrêté ou mis à jour." value={look.reopen} options={[["ask", "Proposer de les rouvrir"], ["auto", "Les rouvrir seules"], ["off", "Ne rien faire"]]} onChange={(reopen) => setLook({ ...look, reopen })} />
      <Choice<View | "last"> label="Première page" value={look.start} options={[["last", "La dernière ouverte"], ...VIEWS.filter(([v]) => !look.hidden.includes(v))]} onChange={(start) => setLook({ ...look, start })} />
      <Choice<Tab> label="Premier onglet d'un projet" value={look.tab} options={TABS} onChange={(tab) => setLook({ ...look, tab })} />
      </section>
      <section>
      <h2>Comportement</h2>
      <Choice label="Ouvrir les sites dans" hint="Un choix fait dans un projet reste prioritaire." value={link} options={(links.length ? links : [{ ...defaultLink(), ready: true }]).map((c) => [JSON.stringify(c.target), c.label])}
        onChange={(v) => { const c = links.find((x) => JSON.stringify(x.target) === v); if (c) { setLink(v); setDefaultLink({ target: c.target, label: c.label }); save({ opens: c.target }); } }} />
      <Choice label="Fermer la fenêtre" hint="« Au besoin » : reste près de l'horloge si un projet ou Claude tourne." value={prefs.close} options={[["auto", "Ranger au besoin"], ["tray", "Toujours ranger"], ["quit", "Tout arrêter et quitter"]]} onChange={(close) => save({ close })} />
      <Choice label="Notifications de Claude" hint="Quand il a fini ou attend ton accord." value={prefs.notify} options={[["always", "Toujours"], ["away", "Si Portique n'est pas devant"], ["off", "Jamais"]]} onChange={(notify) => save({ notify })} />
      {prefs.notify !== "off" && <div className="setting"><span>Essayer une notification<small role="status">{tried}</small></span><button className="btn" onClick={() => { setTried("Regarde en bas à droite de l'écran."); api.tryNotification().catch((e) => setTried(String(e))); }}>Essayer</button></div>}
      </section>
      <section>
      <h2>HoneyClone</h2>
      {sys && !sys.honey && <p className="warn">HoneyClone est introuvable sur cette machine. Un clonage te demandera ton avis, et les paquets ne seront pas vérifiés.</p>}
      <Choice label="Avant de garder un dépôt cloné" hint="Lit le code sans l'exécuter. Quelques secondes pour un projet ordinaire." value={prefs.clone} options={LEVELS} onChange={(clone) => save({ clone })} />
      {prefs.clone === "off" && <p className="warn">Un dépôt dangereux arrivera chez toi sans avertissement.</p>}
      <Choice label="Avant d'installer un paquet" hint="Compare le paquet aux malwares connus. Environ deux secondes." value={prefs.packages} options={LEVELS} onChange={(packages) => save({ packages })} />
      <Switch label="Machine isolée économe" hint="Un seul essai à la fois : plus long, mais ton ordinateur reste fluide." value={prefs.gentle} onChange={(gentle) => save({ gentle })} />
      </section>
      <section>
      <h2>Portique</h2>
      <div className="setting"><span>Version {__VERSION__}<small role="status">{said}</small></span><button className="btn" onClick={ask}>Chercher une mise à jour</button></div>
      <div className="setting"><span>Réglages d'origine<small>Tes projets et tes sessions ne changent pas.</small></span>
        {sure ? <span className="row"><button className="btn stop" onClick={reset}>Remettre à zéro</button><button className="btn" onClick={() => setSure(false)}>Garder</button></span> : <button className="btn" onClick={() => setSure(true)}>Remettre…</button>}
      </div>
      </section>
      </div>
    </section>
  );
}
