// Pipe reader.mjs to a file first. Give the file path as argv[2].
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
const { chromium } = createRequire(new URL('../../../web/package.json', import.meta.url))(
  'playwright-core',
);
const browser = await chromium.launch();
try {
  for (const width of [390, 1440]) {
    const page = await browser.newPage({ viewport: { width, height: 880 } });
    page.setDefaultTimeout(3000);
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(pathToFileURL(resolve(process.argv[2])).href);
    const audit = await page.evaluate(() => {
      const ids = [...document.querySelectorAll('[id]')].map((el) => el.id);
      return {
        broken: [...document.querySelectorAll('a[href^="#"]')]
          .map((a) => a.hash)
          .filter((h) => !document.getElementById(decodeURIComponent(h.slice(1)))),
        duplicate: ids.filter((x, i) => ids.indexOf(x) !== i),
        pages: document.querySelectorAll('nav>a').length,
      };
    });
    console.log(width, audit, errors);
    assert.equal(audit.broken.length, 0);
    assert.equal(audit.duplicate.length, 0);
    const pageIds = await page.locator('article').evaluateAll((els) => els.map((el) => el.id));
    for (const id of pageIds) {
      await page.evaluate((id) => {
        location.hash = id;
      }, id);
      await page.waitForFunction((id) => !document.getElementById(id).hidden, id);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width, id);
    }
    if (width < 880) await page.locator('#menu').click();
    await page.locator('nav a[href="#decisions"]').click();
    await page.locator('#controls select').first().selectOption('Rechecked');
    assert.equal(await page.locator('#decisions tbody tr:visible').count(), 26);
    await page.locator('#search').fill('W03');
    await page.locator('#find a').first().click();
    await page.waitForFunction(
      () => document.querySelector('tr.hit')?.cells[0].textContent === 'W03',
    );
    await page.locator('tr.hit a').click();
    await page.waitForFunction(() => !document.querySelector('#spatial').hidden);
    await page.locator('#spatial a[href="#source--ears.rs"]').first().click();
    await page.waitForFunction(() => !document.getElementById('source--ears.rs').hidden);
    assert.deepEqual(errors, []);
    console.log(width, 'pages including diagnostics', pageIds.length, 'OK');
    await page.close();
  }
} finally {
  await browser.close();
}
