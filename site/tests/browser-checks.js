async (page) => {
  const checks = [], errors = [];
  page.on('pageerror', e => errors.push(e.message));
  const ok = (name, value) => { if (!value) throw Error('Échec : ' + name); checks.push(name); };
  const site = 'http://127.0.0.1:3011';
  const island = page.locator('.island'), status = page.locator('.stage-status');
  const width = async () => Math.round((await island.boundingBox()).width);
  const centre = async locator => { const b = await locator.boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2]; };
  await page.setViewportSize({width: 1280, height: 900});
  await page.goto(site + '/demo/');
  await page.locator('.screen').scrollIntoViewIfNeeded();

  const closed = await width();
  const tab = page.getByRole('tab', {name: 'Voyage'});
  await page.mouse.click(...await centre(tab));
  ok('le clic traverse l’encoche repliée', await tab.getAttribute('aria-selected') === 'true' && await width() === closed);
  await page.waitForTimeout(1400);
  ok('après un clic, elle attend que la souris reparte', await width() === closed);

  await page.mouse.move(10, 10);
  const [x, y] = await centre(island);
  await page.mouse.move(x, y);
  await page.waitForTimeout(500);
  ok('pas d’ouverture avant une seconde', await width() === closed);
  await page.waitForTimeout(1000);
  ok('la souris posée l’ouvre', await width() > closed * 2);

  await page.getByRole('button', {name: 'Pause', exact: true}).click();
  ok('pause de la musique', await page.getByRole('button', {name: 'Lecture', exact: true}).isVisible());
  await page.getByRole('button', {name: 'Piste suivante'}).click();
  ok('piste suivante', (await page.locator('.island-open img').getAttribute('src')).includes('media-2'));
  await page.getByRole('button', {name: 'Accueil', exact: true}).click();
  await page.getByRole('button', {name: 'Ouvrir Minuteurs'}).click();
  await page.getByRole('button', {name: 'Démarrer'}).click();
  await page.waitForTimeout(2300);
  ok('le minuteur décompte', (await page.locator('.live-countdown').innerText()) !== '25:00');
  await page.getByRole('button', {name: 'Fichiers', exact: true}).click();
  ok('page masquée', (await page.locator('.island-open img').getAttribute('src')).includes('locked'));
  await page.getByRole('button', {name: /Déverrouiller/}).click();
  ok('déverrouillée', (await page.locator('.island-open img').getAttribute('src')).endsWith('files.png'));
  await page.mouse.wheel(0, -100);
  await page.waitForTimeout(200);
  ok('la molette change de page', (await status.innerText()).includes('privée') || (await page.locator('.island-open img').getAttribute('src')).includes('clipboard'));
  await page.mouse.move(5, 5);
  await page.waitForTimeout(900);
  ok('après un clic à l’intérieur, elle reste ouverte', await width() > closed * 2);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(400);
  ok('Échap la referme', await width() === closed);
  ok('le minuteur continue repliée', await page.getByRole('button', {name: 'Minuteur', exact: true}).getAttribute('aria-pressed') === 'true');

  await page.getByRole('button', {name: 'Alerte'}).click();
  await page.waitForTimeout(300);
  ok('bannière d’alerte', await width() > closed);
  await page.getByRole('button', {name: 'Masquer'}).click();
  ok('masquage', await island.isHidden());
  await page.getByRole('button', {name: 'Afficher'}).click();
  await page.getByRole('button', {name: 'Ouvrir l’encoche'}).click();
  await page.waitForTimeout(350);
  ok('ouverture au bouton', await width() > closed * 2);
  await page.getByRole('button', {name: 'Replier l’encoche'}).click();
  ok('code relié', (await page.locator('.code-description h3').innerText()).length > 0);

  for (const w of [360, 768, 1440]) {
    await page.setViewportSize({width: w, height: 900});
    for (const path of ['/', '/demo/', '/sous-le-capot/', '/code/', '/histoire/']) {
      const response = await page.goto(site + path);
      await page.waitForTimeout(150);
      const fits = await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
      ok(`${path} à ${w} px`, response.status() === 200 && fits);
    }
  }
  ok('aucune erreur JavaScript', errors.length === 0);
  return {passed: checks.length, checks, errors};
}
