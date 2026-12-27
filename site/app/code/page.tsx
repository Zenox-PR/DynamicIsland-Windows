import CodeExplorer from '../../components/CodeExplorer';
import {route} from '../../components/asset';

export default function Page() {
  return (
    <main id="main" className="wrap narrow">
      <div className="page-heading">
        <h1>Du vrai Rust.</h1>
        <p className="lead">Des extraits du projet, avec leurs lignes et leur empreinte, pour relier chaque geste à son code.</p>
      </div>
      <CodeExplorer/>
      <p className="fineprint">La numérotation correspond aux fichiers sources, modifications non enregistrées comprises. L’empreinte identifie le fichier, fins de ligne normalisées, au moment de la construction du site.</p>
      <p className="hero-links"><a className="pill solid" href={route('/demo/')}>Voir ces gestes dans la démo</a></p>
    </main>
  );
}
