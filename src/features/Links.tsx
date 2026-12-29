import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, type LinkChoice, type LinkTarget } from "../ipc/client";
import { Icon } from "../ui";

interface Saved { target: LinkTarget; label: string }
const FIRST: Saved = { target: { kind: "default" }, label: "Navigateur par défaut" };
const KEY = "liens";
/** Choix fait dans les Paramètres. */
const DEFAULT = "defaut";
const all = (): Record<string, Saved> => { try { return JSON.parse(localStorage.getItem(KEY) ?? "{}"); } catch { return {}; } };
/** Dernier choix, retenu par projet : un site s'ouvre dans Chrome, une application mobile dans l'émulateur. */
const saved = (project = "") => all()[project] ?? all()[DEFAULT] ?? FIRST;
export const defaultLink = () => all()[DEFAULT] ?? FIRST;
export const setDefaultLink = (s: Saved | null) => { const { [DEFAULT]: _, ...rest } = all(); localStorage.setItem(KEY, JSON.stringify(s ? { ...rest, [DEFAULT]: s } : rest)); };

interface Host { open: (url: string, project?: string) => void; menu: (url: string, x: number, y: number, project?: string) => void }
let host: Host | null = null;
export const openLink: Host["open"] = (url, project) => {
  const s = saved(project);
  // Une adresse Expo n'a pas de sens dans un navigateur : on demande où l'ouvrir.
  if (url.startsWith("exp:") && s.target.kind !== "avd" && s.target.kind !== "device") host?.menu(url, innerWidth / 2 - 140, innerHeight / 3, project);
  else host?.open(url, project);
};
export const linkMenu: Host["menu"] = (url, x, y, project) => host?.menu(url, x, y, project);

const below = (e: React.MouseEvent) => { const r = e.currentTarget.getBoundingClientRect(); return [r.right - 280, r.bottom + 6] as const; };

/** « Ouvrir » suivi d'une flèche qui laisse choisir où. */
export function OpenButton({ url, project, main }: { url: string; project?: string; main?: boolean }) {
  const go = main ? "btn go" : "btn";
  return (
    <span className="open-link" onClick={(e) => e.stopPropagation()}>
      <button className={go} title={`${url}\n${saved(project).label}`} onClick={() => openLink(url, project)}><Icon name="open" />Ouvrir</button>
      <button className={go} aria-label={`Choisir où ouvrir ${url}`} title="Choisir où ouvrir" onClick={(e) => linkMenu(url, ...below(e), project)}><Icon name="down" /></button>
    </span>
  );
}

/** Le menu et l'avancement, posés une seule fois dans l'application. */
export function LinkHost({ run }: { run: (f: () => Promise<unknown>) => Promise<boolean> }) {
  const [menu, setMenu] = useState<{ url: string; x: number; y: number; project?: string } | null>(null);
  const [choices, setChoices] = useState<LinkChoice[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  const go = async (url: string, s: Saved, wait: boolean) => {
    if (wait) setBusy(`Ouverture dans ${s.label}. Un émulateur éteint peut mettre plusieurs minutes à démarrer.`);
    await run(() => api.openLink(url, s.target));
    setBusy(null);
  };
  useEffect(() => {
    host = {
      open: (url, project) => { const s = saved(project); go(url, s, s.target.kind === "avd"); },
      menu: (url, x, y, project) => { setCopied(false); setMenu({ url, x, y, project }); api.linkChoices().then(setChoices, () => setChoices([{ ...FIRST, ready: true }])); },
    };
    return () => { host = null; };
  }, [run]);
  useEffect(() => { if (menu && box.current && !box.current.matches(":popover-open")) box.current.showPopover(); }, [menu]);
  // Reste dans la fenêtre, même ouvert près d'un bord.
  useLayoutEffect(() => {
    const b = box.current;
    if (!menu || !b) return;
    b.style.left = `${Math.max(8, Math.min(menu.x, innerWidth - b.offsetWidth - 8))}px`;
    b.style.top = `${Math.max(8, Math.min(menu.y, innerHeight - b.offsetHeight - 8))}px`;
  });

  const pick = (c: LinkChoice) => {
    const s = { target: c.target, label: c.label };
    localStorage.setItem(KEY, JSON.stringify({ ...all(), [menu!.project ?? ""]: s }));
    if (menu!.project) api.setLinkTarget(menu!.project, c.target).catch(() => {});
    box.current?.hidePopover();
    go(menu!.url, s, !c.ready);
  };
  const phone = (c: LinkChoice) => c.target.kind === "avd" || c.target.kind === "device";
  const shown = choices?.filter((c) => phone(c) || !menu?.url.startsWith("exp:"));
  const now = JSON.stringify(saved(menu?.project).target);

  return (
    <>
      {menu && (
        <div ref={box} popover="auto" className="link-menu" role="dialog" aria-label="Où ouvrir cette adresse" onToggle={(e) => { if (e.newState === "closed") setMenu(null); }}>
          <p className="path">{menu.url}</p>
          {!shown ? <p className="hint">Recherche des navigateurs et des appareils…</p> : shown.map((c) => (
            <button key={JSON.stringify(c.target)} aria-current={JSON.stringify(c.target) === now || undefined} onClick={() => pick(c)}>
              <Icon name={phone(c) ? "phone" : "globe"} /><span>{c.label}{c.target.kind === "avd" && <small>{c.ready ? "Émulateur en marche" : "Émulateur à démarrer"}</small>}{c.target.kind === "device" && <small>Téléphone branché</small>}</span>
            </button>
          ))}
          {shown && !shown.length && <p className="hint">Aucun émulateur ni téléphone Android trouvé.</p>}
          <hr />
          <button onClick={() => { navigator.clipboard.writeText(menu.url).then(() => setCopied(true), () => {}); }}><Icon name="copy" /><span role="status">{copied ? "Adresse copiée" : "Copier l'adresse"}</span></button>
        </div>
      )}
      {busy && <p className="toast" role="status">{busy}</p>}
    </>
  );
}
