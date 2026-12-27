import type {Metadata} from 'next';
import './globals.css';
import {route} from '../components/asset';

export const metadata: Metadata = {
  title: 'Dynamic Island pour Windows — Votre Windows, d’un coup d’œil.',
  description: 'Une encoche native pour Windows 11, écrite en Rust : musique, minuteurs, fichiers, et des clics qui passent à travers.',
};

export default function Layout({children}: {children: React.ReactNode}) {
  return (
    <html lang="fr">
      <body>
        <a className="skip" href="#main">Aller au contenu</a>
        <header className="header">
          <div>
            <a href={route('/')} className="brand"><span aria-hidden="true"/>Dynamic Island</a>
            <nav aria-label="Navigation principale">
              <a href={route('/demo/')}>Démo</a>
              <a href={route('/sous-le-capot/')}>Sous le capot</a>
              <a href={route('/code/')}>Code</a>
              <a href={route('/histoire/')}>Journal</a>
            </nav>
          </div>
        </header>
        {children}
        <footer className="footer">
          <p>Projet indépendant pour Windows 11, écrit en Rust. Première version, décembre 2026.</p>
          <p>Sans lien avec Apple ni Microsoft. Dynamic Island est une marque d’Apple Inc. ; Windows est une marque de Microsoft.</p>
        </footer>
      </body>
    </html>
  );
}
