'use client';
import {useState} from 'react';
import dynamic from 'next/dynamic';
import Desktop, {type Source} from './Desktop';

const CodeExplorer = dynamic(() => import('./CodeExplorer'), {loading: () => <p className="fineprint">Chargement du code Rust…</p>});

/** The desktop of the demo, with the Rust behind each gesture. */
export default function Demo() {
  const [source, setSource] = useState<string>('clickthrough');
  const [follow, setFollow] = useState(true);
  return (
    <>
      <Desktop scenarios onSource={(id: Source) => { if (follow) setSource(id); }}/>
      <section className="demo-code" aria-labelledby="code-title">
        <div className="demo-code-head">
          <h2 id="code-title">Le code derrière ce geste.</h2>
          <label><input type="checkbox" checked={follow} onChange={e => setFollow(e.target.checked)}/> Suivre mes interactions</label>
        </div>
        <CodeExplorer compact selected={source} onSelect={id => { setSource(id); setFollow(false); }}/>
      </section>
    </>
  );
}
