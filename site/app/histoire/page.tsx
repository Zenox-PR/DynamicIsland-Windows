const COMMITS = [
  ['3 nov. 2026', 'af15520', 'Un premier prototype', 'La présence minimale se dessine, avec un comportement clavier explicite.'],
  ['3 nov. 2026', '0ac7f9a', 'Ne plus réserver de place', 'L’essai en barre d’application laisse place à une encoche flottante.'],
  ['4 nov. 2026', '114a8f3', 'Un socle flottant stable', 'Déplacement, position mémorisée, masquage et gestion du focus. Sept essais à la main validés.'],
  ['4 nov. 2026', 'f759778', 'Le mode concentration', 'Une ligne de 96 × 4 qui laissait passer les clics. Retiré en décembre, remplacé par mieux.'],
  ['10 nov. 2026', 'e7eee43', 'La bonne session, toujours', 'Les informations et commandes périmées d’un lecteur sont écartées.'],
  ['11 nov. 2026', '7432872', 'Des modules', 'Accueil, pages et activation dans la même fenêtre.'],
  ['11 nov. 2026', '2fdce4e', 'Prendre le temps', 'Minuteurs et cycles Pomodoro, avec pause et reprise.'],
];
const RECENT = [
  ['Six pages et une barre d’onglets', 'Raccourcis, système, presse-papiers et fichiers rejoignent la musique et les minuteurs. La molette passe de l’une à l’autre.'],
  ['Les clics traversants', 'L’encoche repliée ne gêne plus les onglets du navigateur.'],
  ['Windows Hello', 'Les textes copiés et les fichiers restent masqués tant que Windows n’a pas validé.'],
  ['La musique en grand', 'Pochette en plein écran après une minute d’absence, et en option sur l’écran verrouillé.'],
  ['Réglages et menus', 'Une fenêtre de réglages à la manière d’un Mac, et des menus sombres.'],
  ['Une version à installer', 'Un installateur sans droits administrateur et un ZIP, à télécharger depuis l’accueil.'],
  ['Galet', 'L’application prend son nom et son logo.'],
];

export default function Page() {
  return (
    <main id="main" className="wrap narrow">
      <div className="page-heading">
        <h1>Journal.</h1>
        <p className="lead">Ce qui a été fait, et ce qui reste à vérifier.</p>
      </div>
      <h2>Décembre 2026</h2>
      <p className="lead left">Publié en une fois, le 27 décembre.</p>
      <div className="topics">
        {RECENT.map(([title, text]) => <article key={title}><h3>{title}</h3><p>{text}</p></article>)}
      </div>
      <h2 className="section">Novembre 2026</h2>
      <ol className="timeline">
        {COMMITS.map(([date, hash, title, text]) =>
          <li key={hash}><div><time>{date}</time><code>{hash}</code></div><div><h3>{title}</h3><p>{text}</p></div></li>)}
      </ol>
      <aside className="note">
        <h3>Encore à essayer à la main.</h3>
        <p>Le ressenti du délai d’ouverture, le glisser-déposer d’un fichier, le presse-papiers réel, l’écran verrouillé, le pavé tactile et les applications lancées en administrateur.</p>
      </aside>
    </main>
  );
}
