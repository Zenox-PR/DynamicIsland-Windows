import Desktop from '../components/Desktop';
import {asset, route} from '../components/asset';

/** Version of the files that scripts/package.ps1 copies into public/downloads. */
const VERSION = '0.2.0';
const SETUP = `downloads/Galet-${VERSION}-installation.exe`;
const ZIP = `downloads/Galet-${VERSION}-windows-x64.zip`;

const FEATURES = [
  {image: 'media', colour: 'pink', name: 'Multimédia', title: 'Votre musique, sans changer de fenêtre.', text: 'Pochette, titre, avance et commandes du lecteur que Windows expose. Choisissez la source quand il y en a plusieurs.'},
  {image: 'timer', colour: 'orange', name: 'Minuteurs', title: 'Le temps reste sous les yeux.', text: 'Minuteur ou Pomodoro. Le décompte continue dans l’encoche repliée.'},
  {image: 'files', colour: 'cyan', name: 'Fichiers', title: 'Posez-les là, reprenez-les plus tard.', text: 'Glissez un fichier sur l’encoche. Ce n’est qu’une référence : l’original ne bouge pas.'},
  {image: 'clipboard', colour: 'purple', name: 'Presse-papiers', title: 'Retrouvez ce que vous venez de copier.', text: 'Désactivé tant que vous n’avez pas accepté. En mémoire seulement, trente minutes au plus.'},
  {image: 'launcher', colour: 'blue', name: 'Raccourcis', title: 'Vos applis et dossiers.', text: 'Favoris, ordre et éditeur intégré.'},
  {image: 'system', colour: 'green', name: 'Système', title: 'Ce que fait le PC.', text: 'Processeur, mémoire, batterie et réseau, mesurés seulement quand la page est ouverte.'},
];

export default function Home() {
  return (
    <main id="main">
      <section className="hero">
        <p className="eyebrow">Galet pour Windows 11</p>
        <h1>Votre Windows,<br/>d’un coup d’œil.</h1>
        <p className="lead">Une encoche discrète en haut de l’écran pour la musique, les minuteurs et vos fichiers. Elle se fait oublier, et laisse passer vos clics.</p>
        <p className="hero-links">
          <a className="pill solid" href="#telecharger">Télécharger</a>
          <a className="pill" href="#essayer">Essayer ici</a>
          <a className="more" href={route('/sous-le-capot/')}>Voir comment c’est fait</a>
        </p>
      </section>

      <section id="essayer" className="wrap" aria-label="Démonstration interactive">
        <Desktop/>
      </section>

      <section className="wrap section">
        <h2>Repliée, elle reste utile.</h2>
        <p className="lead">Le minuteur en cours, sinon la musique, sinon l’heure.</p>
        <div className="faces">
          {[['compact-clock', 'L’heure et la date'], ['compact-media', 'La musique en cours'], ['compact-timer', 'Le minuteur'], ['alert-timer', 'Une alerte, quelques secondes']].map(([image, caption]) =>
            <figure key={image}><img src={asset(`app/${image}.png`)} alt="" loading="lazy" className={image.startsWith('alert') ? 'banner' : ''}/><figcaption>{caption}</figcaption></figure>)}
        </div>
      </section>

      <section className="wrap section">
        <h2>Elle ne vous bloque jamais.</h2>
        <p className="lead">Une encoche en haut de l’écran tombe sur les onglets et les favoris. Celle-ci les laisse cliquables.</p>
        <ol className="steps">
          <li><strong>Cliquez</strong><span>Le clic traverse l’encoche repliée et atteint la fenêtre derrière.</span></li>
          <li><strong>Restez</strong><span>La souris posée environ une seconde l’ouvre, sans prendre votre clavier.</span></li>
          <li><strong>Partez</strong><span>Elle se referme. Un clic à l’intérieur la garde ouverte.</span></li>
        </ol>
      </section>

      <section className="wrap section">
        <h2>Tout est à un onglet.</h2>
        <p className="lead">Images dessinées par l’application elle-même, avec des données d’exemple.</p>
        <div className="bento">
          {FEATURES.map(f =>
            <article key={f.image} className="card">
              <p className={'kicker ' + f.colour}>{f.name}</p>
              <h3>{f.title}</h3>
              <p>{f.text}</p>
              <img src={asset(`app/${f.image}.png`)} alt={`Page ${f.name} de l’encoche`} width={768} height={336} loading="lazy"/>
            </article>)}
        </div>
      </section>

      <section className="wrap section">
        <h2>Et quand vous vous éloignez.</h2>
        <p className="lead">La pochette prend tout l’écran. Toute touche ou tout mouvement le referme.</p>
        <div className="screens">
          <figure><img src={asset('app/ambient.png')} alt="Musique en grand écran : pochette, titre et heure" loading="lazy"/><figcaption><strong>Musique en grand.</strong> Après une minute sans clavier ni souris.</figcaption></figure>
          <figure><div className="lock-shot"><img src={asset('app/lock.png')} alt="Image d’écran verrouillé composée avec la pochette" loading="lazy"/><span aria-hidden="true">14:32<small>dimanche 27 décembre</small></span></div><figcaption><strong>Sur l’écran verrouillé.</strong> En option « Grand » : votre image revient ensuite. L’horloge, en haut, est celle de Windows.</figcaption></figure>
        </div>
      </section>

      <section className="wrap section">
        <h2>Privé par construction.</h2>
        <p className="lead">Aucun compte, aucun serveur, aucune télémétrie. Tout reste sur le PC.</p>
        <div className="bento">
          <article className="card">
            <p className="kicker blue">Windows Hello</p>
            <h3>Vos textes et fichiers, masqués.</h3>
            <p>La vérification est faite par Windows : l’application ne voit ni votre code ni votre visage. C’est un masque à l’écran, pas un chiffrement.</p>
            <img src={asset('app/locked.png')} alt="Page Fichiers masquée, bouton Déverrouiller" width={768} height={336} loading="lazy"/>
          </article>
          <article className="card">
            <p className="kicker purple">Menu de l’icône</p>
            <h3>Sombre, court, au clavier.</h3>
            <p>Un menu Windows natif, redessiné : ses sous-menus et son clavier restent ceux du système.</p>
            <img className="menu-shot" src={asset('app/menu.png')} alt="Menu sombre de l’icône avec le sous-menu Aller à" loading="lazy"/>
          </article>
        </div>
      </section>

      <section className="wrap section numbers">
        <h2>Du Rust, et rien de trop.</h2>
        <p className="lead">Ni WebView ni Electron : une fenêtre Windows dessinée pixel par pixel, qui dort quand rien ne change.</p>
        <dl>
          <div><dt>4</dt><dd>crates Rust aux rôles séparés</dd></div>
          <div><dt>≈ 20 Mio</dt><dd>de mémoire de travail, repliée<small>Banc local de décembre 2026, sur une machine.</small></dd></div>
          <div><dt>0 s</dt><dd>de processeur relevé au repos, sur 30 s<small>Ce qui ne signifie pas zéro travail.</small></dd></div>
        </dl>
        <p className="hero-links"><a className="pill" href={route('/code/')}>Lire le code</a><a className="more" href={route('/sous-le-capot/')}>L’architecture</a></p>
      </section>

      <section id="telecharger" className="wrap section closing">
        <img className="logo" src={asset('galet.svg')} alt="Logo Galet" width={88} height={88}/>
        <h2>Installez Galet.</h2>
        <p className="lead">Windows 11, 64 bits. Gratuit pour un usage non commercial, sans compte et sans droits administrateur.</p>
        <p className="hero-links">
          <a className="pill solid big" href={asset(SETUP)} download>Télécharger pour Windows</a>
          <a className="more" href={asset(ZIP)} download>Version ZIP, sans installation</a>
        </p>
        <p className="fine">Version {VERSION} · environ 2,5 Mo · <a href={asset('downloads/SHA256SUMS.txt')}>empreintes SHA-256</a></p>
        <ol className="steps">
          <li><strong>Ouvrez le fichier</strong><span>Le programme n’est pas signé : Windows peut afficher « Windows a protégé votre ordinateur ».</span></li>
          <li><strong>Confirmez</strong><span>« Informations complémentaires », puis « Exécuter quand même », si le fichier vient bien de cette page.</span></li>
          <li><strong>C’est prêt</strong><span>Un message de bienvenue explique comment l’ouvrir, et le quitter.</span></li>
        </ol>
        <p className="fine">Si le « Contrôle intelligent des applications » de Windows est activé, il bloque les programmes non signés, sans exception possible pour une seule application.</p>
        <p className="hero-links"><a className="more" href={route('/histoire/')}>Suivre le journal du projet</a></p>
      </section>
    </main>
  );
}
