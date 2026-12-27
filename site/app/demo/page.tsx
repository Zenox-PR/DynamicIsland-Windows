import Demo from '../../components/Demo';

export default function Page() {
  return (
    <main id="main" className="wrap">
      <div className="page-heading">
        <h1>À vous de jouer.</h1>
        <p className="lead">Un bureau fictif, les règles de l’application et son vrai code.</p>
      </div>
      <Demo/>
      <p className="fineprint">Le navigateur ne contrôle rien sur votre ordinateur : musique silencieuse, fichiers et textes inventés, Windows Hello simulé. Les images de l’encoche sont dessinées par l’application ; la page web ne certifie pas son comportement natif.</p>
    </main>
  );
}
