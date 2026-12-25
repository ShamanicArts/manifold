// Build a self-contained reading copy. Uses the existing web project's locked Markdown renderer.
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const root = new URL('./', import.meta.url);
const MarkdownIt = createRequire(new URL('../../../web/package.json', root))('markdown-it');
const md = new MarkdownIt({ html: false, linkify: false, typographer: false }).disable('image');
const read = (f) => readFileSync(new URL(f, root), 'utf8');
const esc = md.utils.escapeHtml;
const contents = [
  ['README', 'Start here'],
  ['decisions', 'Decision register'],
  ['checkpoint-g', 'Latest results · G and H'],
  ['synth-panel', 'Compare · Synths'],
  ['sampler-panel', 'Compare · Samplers'],
  ['sequencer-panel', 'Compare · Sequencers'],
  ['logic-panel', 'Compare · Modular systems'],
  ['latest', 'Sixth checkpoint'],
  ['verification', 'Earlier verification'],
  ['recheck-physics', 'Recheck · Synthesis'],
  ['recheck-sampling', 'Recheck · Sampling'],
  ['recheck-time', 'Recheck · Time and hosts'],
  ['hardware', 'Hardware patches'],
  ['logic', 'Logic and memory'],
  ['organ', 'Tonewheels and ensembles'],
  ['vocoder', 'Channel vocoders'],
  ['sync', 'Sync and hardware clocks'],
  ['synthesis', 'Oscillators and partials'],
  ['physical', 'Acoustic instruments'],
  ['circuits', 'Filters and circuits'],
  ['sampling', 'Samplers and spectra'],
  ['analysis', 'Signals to gestures'],
  ['performance', 'Performance and time'],
  ['composition', 'Composition'],
  ['runtime', 'Graph and modulation'],
  ['interaction', 'Controls and feedback'],
  ['stereo', 'Stereo route test'],
  ['effects', 'Dynamics and rooms'],
  ['spatial', 'Space and listeners'],
  ['learning', 'Learning and fitting'],
  ['hosts', 'Hosts and delivery'],
  ['inventory', 'Port index'],
];
const available = new Set(readdirSync(fileURLToPath(root)));
for (const f of available)
  if (f.endsWith('.md') && !contents.some(([k]) => f === k + '.md'))
    throw Error('Index new chapter ' + f);
const state = {};
md.renderer.rules.link_open = (tokens, i, opts, env, self) => {
  const t = tokens[i],
    href = t.attrGet('href');
  if (!/^https?:/.test(href)) {
    const [file, fragment] = (href.startsWith('./') ? href.slice(2) : href).split('#');
    if (file && !available.has(file)) throw Error('Missing file: ' + file);
    if (!file || file.endsWith('.md'))
      t.attrSet(
        'href',
        '#' + (file ? file.slice(0, -3) : state.id) + (fragment ? '--' + fragment : ''),
      );
    else t.attrSet('href', '#source--' + file);
  } else {
    t.attrSet('rel', 'noreferrer');
    t.attrSet('target', '_blank');
  }
  return self.renderToken(tokens, i, opts);
};
md.renderer.rules.heading_open = (tokens, i, opts, env, self) => {
  const t = tokens[i],
    title = tokens[i + 1].content;
  if (t.tag !== 'h1') {
    const slug = title
      .toLowerCase()
      .replace(/[^\p{L}\p{N} _-]/gu, '')
      .replaceAll(' ', '-');
    const key = state.id + '--' + slug;
    t.attrSet('id', key);
    if (t.tag === 'h2') state.headings.push('<a href="#' + esc(key) + '">' + esc(title) + '</a>');
  }
  return self.renderToken(tokens, i, opts);
};
const nav = contents
  .map(
    ([id, title], i) =>
      '<a href="#' + id + '"><span>' + String(i).padStart(2, '0') + '</span>' + esc(title) + '</a>',
  )
  .join('');
const articles = contents
  .map(([id, title], i) => {
    state.id = id;
    state.headings = [];
    let html = md.render(read(id + '.md'));
    const sections = state.headings.length
      ? '<details class="outline"><summary>In this chapter</summary>' +
        state.headings.join('') +
        '</details>'
      : '';
    const next = contents[i + 1] || contents[0];
    return (
      '<article data-page="' +
      id +
      '" id="' +
      id +
      '"><div class="eyebrow">Manifold &nbsp; / &nbsp; ' +
      String(i).padStart(2, '0') +
      ' &nbsp; / &nbsp; ' +
      esc(title) +
      '</div>' +
      html.replace('</h1>', '</h1>' + sections) +
      '<a class="next" href="#' +
      next[0] +
      '">Next &nbsp; → &nbsp; ' +
      esc(next[1]) +
      '</a></article>'
    );
  })
  .join('\n');
const sources = [...available]
  .sort()
  .filter((f) => /\.(rs|mjs|sh|py|json|template)$/.test(f))
  .map(
    (f) =>
      '<article data-page="source--' +
      f +
      '" id="source--' +
      f +
      '"><div class="eyebrow">Diagnostic source &nbsp; / &nbsp; <a href="#verification">Runbook</a></div><h1>' +
      f +
      '</h1><pre><code>' +
      esc(read(f)) +
      '</code></pre></article>',
  )
  .join('\n');
const base = read('reader.template');
process.stdout.write(
  base.replace('<!--NAV-->', () => nav).replace('<!--DOCS-->', () => articles + '\n' + sources),
);
