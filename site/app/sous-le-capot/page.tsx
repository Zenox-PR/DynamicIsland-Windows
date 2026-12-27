import Architecture from '../../components/Architecture';
import {route} from '../../components/asset';

const TOPICS = [
  ['Une fenêtre, pas un navigateur', 'Une fenêtre Win32 flottante et transparente, sans réservation de bureau. L’application dessine ses pixels elle-même, écrit le texte avec GDI et présente le tout avec UpdateLayeredWindow.', 'island-windows/src/surface.rs'],
  ['Des clics qui traversent', 'Repliée, la fenêtre porte WS_EX_TRANSPARENT. L’entrée brute Windows signale la souris, dans cet état seulement, sans crochet ni interrogation périodique. Une règle pure décide quand l’immobilité vaut une demande d’ouverture.', 'island-core/src/dwell.rs'],
  ['L’animation a une fin', 'La transition suit t²(3−2t), 220 ms à l’ouverture et 180 ms à la fermeture. Le minuteur d’image s’arrête ensuite. La réduction des animations de Windows est respectée.', 'island-core/src/lib.rs'],
  ['Windows comme source de musique', 'L’application lit les sessions que les lecteurs déclarent à Windows. Elle n’inspecte aucun onglet. Une commande périmée est refusée, jamais redirigée vers un autre lecteur.', 'island-windows/src/media.rs'],
  ['Dormir quand rien ne change', 'La boucle attend les messages de Windows. Les mesures système ne tournent que page ouverte, et un minuteur replié se réveille à son échéance.', 'island-core/src/timer.rs'],
  ['Un menu sombre, resté natif', 'Seuls la taille et les pixels des menus sont redessinés. Windows garde le clavier et les sous-menus, et le contraste élevé rend le menu système.', 'island-windows/src/dark_menu.rs'],
];

export default function Page() {
  return (
    <main id="main" className="wrap narrow">
      <div className="page-heading">
        <h1>Sous le capot.</h1>
        <p className="lead">Du geste à l’état, de l’état au pixel : quatre crates Rust, chacune avec un rôle.</p>
      </div>
      <Architecture/>
      <div className="topics">
        {TOPICS.map(([title, text, file]) =>
          <article key={title}><h2>{title}</h2><p>{text}</p><code>{file}</code></article>)}
      </div>
      <section className="section">
        <h2>Ce site.</h2>
        <p className="lead">Next.js et React, exportés en pages statiques. Les images de l’encoche sortent du moteur de dessin de l’application ; les extraits Rust sont copiés du code au moment de la construction.</p>
      </section>
      <aside className="note">
        <h3>Ce qui n’est pas encore prouvé.</h3>
        <p>116 tests automatiques passent en décembre 2026. Restent à essayer à la main : le glisser-déposer, le presse-papiers réel, le lecteur d’écran, plusieurs écrans et les jeux en plein écran.</p>
      </aside>
      <p className="hero-links"><a className="pill solid" href={route('/code/')}>Lire le code</a><a className="more" href={route('/histoire/')}>Le journal du projet</a></p>
    </main>
  );
}
