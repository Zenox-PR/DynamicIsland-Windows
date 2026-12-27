'use client';
import {asset} from './asset';
import {clock, type Countdown} from '../simulation/model';

export type Page = 'home' | 'media' | 'timer' | 'launcher' | 'system' | 'clipboard' | 'files';
export const PAGES: {id: Page; name: string}[] = [
  {id: 'home', name: 'Accueil'},
  {id: 'media', name: 'Multimédia'},
  {id: 'timer', name: 'Minuteurs'},
  {id: 'launcher', name: 'Raccourcis'},
  {id: 'system', name: 'Système'},
  {id: 'clipboard', name: 'Presse-papiers'},
  {id: 'files', name: 'Fichiers'},
];
export const TRACKS = [{title: 'La lumière du matin', length: 214}, {title: 'Les heures bleues', length: 186}];
export type Player = {track: number; playing: boolean; position: number};

type Spot = {label: string; rect: [number, number, number, number]; press: () => void; current?: boolean};
/** Rectangles in DIP, the same as `island-ui/src/navigation.rs` and `media.rs`. */
function Hotspot({label, rect: [left, top, right, bottom], press, current}: Spot) {
  return (
    <button type="button" className="spot" aria-label={label} title={label} aria-current={current ? 'page' : undefined}
      style={{left: `${left / 3.84}%`, top: `${top / 1.68}%`, width: `${(right - left) / 3.84}%`, height: `${(bottom - top) / 1.68}%`}}
      onClick={press}/>
  );
}

export default function Island({page, player, timer, now, unlocked, setPage, setPlayer, onTimer, onUnlock, say}: {
  page: Page; player: Player; timer: Countdown; now: number; unlocked: boolean;
  setPage: (p: Page) => void; setPlayer: (p: Player) => void; onTimer: (reset: boolean) => void;
  onUnlock: () => void; say: (text: string) => void;
}) {
  const locked = !unlocked && (page === 'clipboard' || page === 'files');
  const track = TRACKS[player.track];
  const image = page === 'media'
    ? `media${player.track ? '-2' : ''}${player.playing ? '' : '-paused'}`
    : page === 'timer'
      ? timer.state === 'running' ? 'timer' : timer.state === 'paused' ? 'timer-paused' : 'timer-ready'
      : locked ? (page === 'files' ? 'locked' : 'locked-clipboard') : page;
  const name = PAGES.find(p => p.id === page)!.name;
  const skip = (step: number) => setPlayer({...player, track: (player.track + step + TRACKS.length) % TRACKS.length, position: 0});
  const remaining = timer.remaining(now);
  return (
    <div className="island-open">
      <img src={asset(`app/${image}.png`)} width={768} height={336} draggable={false}
        alt={`Encoche ouverte, page ${name}${locked ? ', masquée par Windows Hello' : ''}`}/>
      {PAGES.map((p, i) => <Hotspot key={p.id} label={p.name} current={p.id === page} rect={[18 + 31 * i, 7, 49 + 31 * i, 33]} press={() => setPage(p.id)}/>)}
      <Hotspot label="Réglages" rect={[334, 7, 365, 33]} press={() => say('Dans l’application, les réglages s’ouvrent dans leur propre fenêtre.')}/>

      {page === 'home' && PAGES.slice(1).map((p, i) => {
        const x = 16 + (i % 2) * 180, y = 40 + Math.floor(i / 2) * 41;
        return <Hotspot key={p.id} label={`Ouvrir ${p.name}`} rect={[x, y, x + 172, y + 38]} press={() => setPage(p.id)}/>;
      })}

      {page === 'media' && <>
        <div className="live-bar media-bar"><i style={{width: `${player.position / track.length * 100}%`}}/></div>
        <span className="live-time">{clock(Math.floor(player.position) * 1000)} / {clock(track.length * 1000)}</span>
        <Hotspot label="Piste précédente" rect={[132, 124, 168, 160]} press={() => skip(-1)}/>
        <Hotspot label={player.playing ? 'Pause' : 'Lecture'} rect={[174, 124, 210, 160]} press={() => setPlayer({...player, playing: !player.playing})}/>
        <Hotspot label="Piste suivante" rect={[216, 124, 252, 160]} press={() => skip(1)}/>
      </>}

      {page === 'timer' && <>
        <span className="live-countdown">{clock(remaining)}</span>
        <div className="live-bar timer-bar"><i style={{width: `${(1 - remaining / timer.duration()) * 100}%`}}/></div>
        <Hotspot label={timer.label()} rect={[24, 123, 148, 151]} press={() => onTimer(false)}/>
        <Hotspot label="Réinitialiser" rect={[156, 123, 260, 151]} press={() => onTimer(true)}/>
      </>}

      {locked && <Hotspot label="Déverrouiller avec Windows Hello (simulé)" rect={[132, 118, 252, 146]} press={onUnlock}/>}
    </div>
  );
}
