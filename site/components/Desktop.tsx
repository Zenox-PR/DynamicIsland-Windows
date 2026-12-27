'use client';
import {useEffect, useRef, useState} from 'react';
import {Countdown, Dwell, visible} from '../simulation/model';
import Island, {PAGES, TRACKS, type Page, type Player} from './Island';
import {asset} from './asset';

export type Source = 'transition' | 'clickthrough' | 'modules' | 'media' | 'timer' | 'visibility' | 'render';
type Face = 'clock' | 'media' | 'timer';

const TABS = [
  {name: 'Recettes', title: 'Tarte aux pommes', text: 'Quatre pommes, une pâte, un peu de cannelle. Quarante minutes au four.'},
  {name: 'Météo', title: 'Demain, grand soleil', text: 'Douze degrés l’après-midi, vent faible. Une bonne journée pour marcher.'},
  {name: 'Voyage', title: 'Trois jours à la mer', text: 'Départ vendredi soir, retour lundi. Il reste à réserver le train.'},
  {name: 'Messagerie', title: 'Aucun nouveau message', text: 'Tout est lu. Profitez-en.'},
  {name: 'Musique', title: 'Vos écoutes récentes', text: 'La lumière du matin, Les heures bleues et quelques autres.'},
];
/** The rest delay and the tolerated movement of `island-windows/src/click_through.rs`. */
const REST = 1000, SLACK = 4, LEAVE = 350;

export default function Desktop({scenarios = false, onSource}: {scenarios?: boolean; onSource?: (id: Source) => void}) {
  const [open, setOpen] = useState(false);
  const [page, setPage] = useState<Page>('media');
  const [face, setFace] = useState<Face>('media');
  const [player, setPlayer] = useState<Player>({track: 0, playing: true, position: 42});
  const [now, setNow] = useState(0);
  const [tab, setTab] = useState(0);
  const [alert, setAlert] = useState('');
  const [unlocked, setUnlocked] = useState(false);
  const [hidden, setHidden] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const [resting, setResting] = useState(false);
  const [message, setMessage] = useState('Cliquez un onglet sous l’encoche : le clic passe à travers. Posez la souris dessus une seconde pour l’ouvrir.');

  const island = useRef<HTMLDivElement>(null), opener = useRef<HTMLButtonElement>(null);
  const timer = useRef(new Countdown()), dwell = useRef(new Dwell());
  const restTimer = useRef<ReturnType<typeof setTimeout>>(undefined), leaveTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const pinned = useRef(false), openRef = useRef(false), pageRef = useRef(page);
  openRef.current = open;
  pageRef.current = page;

  const form = visible(hidden, fullscreen);
  const source = (id: Source, text?: string) => { onSource?.(id); if (text) setMessage(text); };

  function cancelRest() { clearTimeout(restTimer.current); setResting(false); }
  function show(next: boolean, keep = false) {
    cancelRest();
    clearTimeout(leaveTimer.current);
    pinned.current = next && keep;
    if (next === openRef.current) return;
    openRef.current = next;
    setOpen(next);
    setAlert('');
    if (!next) setUnlocked(false);
    source('transition', next ? 'Ouverte : elle reçoit les clics. La molette change d’onglet, Échap la referme.' : 'Repliée : les clics repassent derrière.');
  }
  function goTo(next: Page) {
    setPage(next);
    const protectedPage = next === 'clipboard' || next === 'files';
    source(next === 'media' ? 'media' : next === 'timer' ? 'timer' : 'modules',
      protectedPage && !unlocked ? 'Page privée : masquée tant que Windows Hello n’a pas répondu.' : `Page ${PAGES.find(p => p.id === next)!.name}.`);
  }

  // The closed island never receives the pointer: the desktop watches where it rests.
  function pointer(event: React.PointerEvent, pressed: boolean) {
    if (event.pointerType === 'touch' || openRef.current || form === 'hidden') return;
    const box = island.current!.getBoundingClientRect();
    const inside = event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
    const next = dwell.current.pointer(inside, [event.clientX, event.clientY], pressed, SLACK);
    if (next === 'start') {
      clearTimeout(restTimer.current);
      setResting(true);
      restTimer.current = setTimeout(() => { if (dwell.current.fire()) { setResting(false); show(true); source('clickthrough'); } }, REST);
    } else if (next === 'stop') cancelRest();
    if (pressed && inside) source('clickthrough', 'Le clic est passé derrière l’encoche. Elle attend que la souris reparte.');
  }
  function leave() {
    clearTimeout(leaveTimer.current);
    if (!pinned.current) leaveTimer.current = setTimeout(() => show(false), LEAVE);
  }
  function close(refocus: boolean) {
    show(false);
    dwell.current.collapsed(true);
    if (refocus) opener.current?.focus({preventScroll: true});
  }

  // One tick a second, only while something on screen changes.
  const running = timer.current.state === 'running';
  useEffect(() => {
    if (!running && !(player.playing && open && page === 'media')) return;
    const id = setInterval(() => {
      const at = performance.now();
      if (timer.current.settle(at)) setAlert('alert-timer');
      setNow(at);
      if (player.playing) setPlayer(p => ({...p, position: (p.position + 1) % TRACKS[p.track].length}));
    }, 1000);
    return () => clearInterval(id);
  }, [running, player.playing, open, page]);

  // The wheel turns the pages of the open island instead of scrolling the site.
  useEffect(() => {
    const element = island.current;
    if (!element) return;
    function wheel(event: WheelEvent) {
      if (!openRef.current) return;
      event.preventDefault();
      const at = PAGES.findIndex(p => p.id === pageRef.current) + Math.sign(event.deltaY);
      if (PAGES[at]) { pageRef.current = PAGES[at].id; goTo(PAGES[at].id); }
    }
    element.addEventListener('wheel', wheel, {passive: false});
    return () => element.removeEventListener('wheel', wheel);
  });
  useEffect(() => () => { clearTimeout(restTimer.current); clearTimeout(leaveTimer.current); }, []);
  // Escape closes even when the control that had the focus has just disappeared.
  useEffect(() => {
    if (!open) return;
    const escape = (event: KeyboardEvent) => { if (event.key === 'Escape') close(true); };
    window.addEventListener('keydown', escape);
    return () => window.removeEventListener('keydown', escape);
  });

  function onTimer(reset: boolean) {
    const at = performance.now();
    if (reset) timer.current.reset(); else timer.current.primary(at);
    setNow(at);
    if (!reset) setFace('timer');
    source('timer', 'Le temps suit une échéance : replier ne met pas le minuteur en pause.');
  }
  function chooseFace(next: Face) {
    close(false);
    setFace(next);
    setAlert('');
    source('render', 'Repliée, elle montre le minuteur en cours, sinon la musique, sinon l’heure.');
  }
  function banner(name: string) {
    close(false);
    setAlert(name);
    source('render', 'Une alerte élargit un instant l’encoche repliée.');
  }

  const compact = alert || `compact-${face}`;
  return (
    <div className="stage">
      <div className={'screen' + (fullscreen ? ' is-fullscreen' : '')}
        onPointerMove={e => pointer(e, false)}
        onPointerLeave={e => { if (!openRef.current) { dwell.current.pointer(false, [e.clientX, e.clientY], false, SLACK); cancelRest(); } }}
        onPointerDown={e => { if (openRef.current && !island.current!.contains(e.target as Node)) show(false); else pointer(e, true); }}>
        <div className="browser">
          <div className="browser-tabs" role="tablist" aria-label="Onglets du navigateur fictif">
            {TABS.map((t, i) => <button type="button" role="tab" key={t.name} aria-selected={i === tab} onClick={() => setTab(i)}><i/>{t.name}</button>)}
          </div>
          <div className="browser-page">
            <h4>{TABS[tab].title}</h4>
            <p>{TABS[tab].text}</p>
          </div>
        </div>

        <div ref={island} className={'island' + (open ? ' is-open' : '') + (alert && !open ? ' is-banner' : '') + (resting ? ' is-resting' : '')}
          hidden={form === 'hidden'}
          onPointerEnter={() => clearTimeout(leaveTimer.current)} onPointerLeave={() => { if (openRef.current) leave(); }}
          onPointerDown={() => { if (openRef.current) pinned.current = true; }}>
          {open
            ? <Island page={page} player={player} timer={timer.current} now={now} unlocked={unlocked}
                setPage={goTo} setPlayer={p => { setPlayer(p); source('media', 'Lecture silencieuse et fictive : rien n’est envoyé à Windows.'); }}
                onTimer={onTimer} say={setMessage}
                onUnlock={() => { setUnlocked(true); source('modules', 'Windows Hello validé (simulé). La page reste visible jusqu’à la fermeture.'); }}/>
            : <img className="island-face" src={asset(`app/${compact}.png`)} draggable={false}
                alt={alert ? 'Alerte dans l’encoche' : 'Encoche repliée'}/>}
        </div>
        {fullscreen && <p className="screen-note">Plein écran : l’encoche s’efface.</p>}
      </div>

      <div className="controls">
        <button type="button" ref={opener} className="pill solid" disabled={form === 'hidden'}
          onClick={() => { if (open) close(false); else { show(true, true); source('transition'); } }}>
          {open ? 'Replier l’encoche' : 'Ouvrir l’encoche'}
        </button>
        <div className="segmented" role="group" aria-label="Contenu de l’encoche repliée">
          {([['clock', 'Heure'], ['media', 'Musique'], ['timer', 'Minuteur']] as const).map(([id, label]) =>
            <button type="button" key={id} aria-pressed={!open && !alert && face === id} onClick={() => chooseFace(id)}>{label}</button>)}
        </div>
        <button type="button" className="pill" onClick={() => banner(alert === 'alert-battery' ? 'alert-unlock' : 'alert-battery')}>Alerte</button>
        {scenarios && <>
          <button type="button" className="pill" aria-pressed={hidden} onClick={() => { close(false); setHidden(!hidden); source('visibility', hidden ? 'Encoche affichée.' : 'Masquée temporairement, comme depuis le menu de l’icône.'); }}>{hidden ? 'Afficher' : 'Masquer'}</button>
          <button type="button" className="pill" aria-pressed={fullscreen} onClick={() => { close(false); setFullscreen(!fullscreen); source('visibility'); }}>Plein écran</button>
        </>}
      </div>
      <p className="stage-status" role="status">{message}</p>
    </div>
  );
}
