#!/usr/bin/env node
// Generates a standalone, zero-dependency dark-themed HTML acoustic lab report
// (<outDir>/index.html) usable in any browser without Widget Hole or external CDNs.

import fs from 'node:fs';
import path from 'node:path';

function esc(s) {
  return String(s ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function badge(grade) {
  const g = String(grade || 'INFO').toUpperCase();
  const cls = g === 'PASS' ? 'pass' : g === 'WARN' ? 'warn' : g === 'FAIL' ? 'fail' : 'info';
  return `<span class="badge ${cls}">${esc(g)}</span>`;
}

function fmt(v, suffix = '') {
  if (v === null || v === undefined || Number.isNaN(v)) return '—';
  return `${v}${suffix}`;
}

function renderTable(headers, rows) {
  const th = headers.map((h) => `<th>${esc(h)}</th>`).join('');
  const tr = rows.map((r) => `<tr>${r.map((cell) => `<td>${cell}</td>`).join('')}</tr>`).join('\n');
  return `<div class="table-wrap"><table><thead><tr>${th}</tr></thead><tbody>${tr}</tbody></table></div>`;
}

function renderPlots(plots) {
  if (!plots || !plots.length) return '';
  return `<div class="plot-grid">${plots
    .map(
      (p) =>
        `<figure class="plot-card"><img src="plots/${esc(p)}" alt="${esc(p)}" loading="lazy" onclick="openLightbox(this.src, this.alt)"/><figcaption>${esc(p)} <span class="hint">(click to zoom)</span></figcaption></figure>`,
    )
    .join('\n')}</div>`;
}

function renderAuditionDeck(items, family) {
  const filtered = (items || []).filter((x) => x.family === family);
  if (!filtered.length) return '';
  const cards = filtered
    .map((item) => {
      const hasDry = Boolean(item.dryAudio);
      return `
      <div class="audio-card" data-wet="${esc(item.wetAudio)}" data-dry="${esc(item.dryAudio || '')}" data-mode="wet">
        <div class="audio-head">
          <div class="audio-title">${esc(item.label)}</div>
          <div class="audio-meta">
            <span class="pill">${fmt(item.matched_lufs, ' LUFS')}</span>
            <span class="pill">${fmt(item.matched_true_peak_dBTP, ' dBTP')}</span>
            <span class="pill">Gain ${item.gain_applied_dB >= 0 ? '+' : ''}${fmt(item.gain_applied_dB, ' dB')}</span>
          </div>
        </div>
        <div class="audio-controls">
          <button type="button" class="btn play-btn" onclick="togglePlay(this)">Play</button>
          ${
            hasDry
              ? `<div class="seg">
                  <button type="button" class="seg-btn active" data-target="wet" onclick="switchMode(this,'wet')">Wet</button>
                  <button type="button" class="seg-btn" data-target="dry" onclick="switchMode(this,'dry')">Dry</button>
                </div>`
              : `<span class="pill">Synth Direct</span>`
          }
          <input type="range" class="scrubber" min="0" max="1000" value="0" oninput="seekAudio(this)" />
          <span class="time-readout">0:00 / 0:00</span>
        </div>
      </div>`;
    })
    .join('\n');
  return `<div class="audition-section"><h4>LUFS-Matched Musical Audition (-16 LUFS, ITU-R BS.1770-4, zero autoplay, single active player)</h4><div class="audio-grid">${cards}</div></div>`;
}

export function buildHtmlReport(outDir) {
  const metricsPath = path.join(outDir, 'metrics.json');
  const m = JSON.parse(fs.readFileSync(metricsPath, 'utf8'));
  const f = m.families || {};

  // Collect global summary counts & ranked fails/warns
  const findings = [];
  const collect = (family, rows, metricSummary) => {
    for (const r of rows || []) {
      if (r.grade === 'FAIL' || r.grade === 'WARN') {
        findings.push({
          family,
          grade: r.grade,
          name: r.label || r.key || r.topology,
          summary: metricSummary(r),
        });
      }
    }
  };
  collect(
    'Nonlinear',
    f.nonlinear?.results,
    (r) =>
      `Alias ${r.mean_aliasing_dBc} dBc | CCIF fold ${r.ccif_inband_fold_dB} dB | SMPTE ${r.smpte_imd_dB} dB`,
  );
  collect(
    'Reverb',
    f.reverb?.results,
    (r) =>
      `Late eta ${r.echo_density_late} | tmix ${r.mixing_time_ms} ms | Mid corr ${r.stereo_corr_mid} | ModePk ${r.tail_modal_peak_to_med_dB} dB`,
  );
  collect(
    'AnalogFilter',
    f.filters?.analog,
    (r) =>
      `${r.topology} ${r.oversample}x | Res10k err ${r.res10k_tuning_err_cents} ct | fc14k err ${r.fc14k_err_pct}%`,
  );
  collect(
    'EQ8',
    f.filters?.eq8,
    (r) =>
      `Bell @${r.target_Hz} Hz | max cramp err ${r.max_nyquist_cramp_err_dB} dB | upper skirt ${r.upper_skirt_err_dB} dB`,
  );
  if (f.filters?.multiband_split && f.filters.multiband_split.grade !== 'PASS') {
    findings.push({
      family: 'Crossover',
      grade: f.filters.multiband_split.grade,
      name: 'multibandSplit (Low+Mid+High sum)',
      summary: `Max ripple ${f.filters.multiband_split.max_ripple_dB} dB (220Hz: ${f.filters.multiband_split.gain_at_220Hz_dB} dB, 2800Hz: ${f.filters.multiband_split.gain_at_2800Hz_dB} dB)`,
    });
  }
  collect(
    'Dynamics',
    f.dynamics?.results,
    (r) =>
      `ISP TP ${r.isp_zone_true_peak_dBTP} dBTP | Atk overshoot ${r.attack_overshoot_dB} dB | Click ${r.attack_hf_click_dB} dB`,
  );
  collect(
    'Spectral',
    f.spectral?.pitch_processors,
    (r) =>
      `Neutral MOS ${r.neutral_zimtohrli_mos} | +7st HNR ${r.poly_hnr_up7_dB} dB | Break crest ${r.break_crest_up7_dB} dB (dry ${r.dry_break_crest_dB}) | Formant dist ${r.formant_env_dist_up7_dB} dB`,
  );
  collect(
    'Synths',
    f.synths?.results,
    (r) =>
      `Max intonation err ${r.max_abs_intonation_cents} ct | High-note alias ${r.worst_high_note_alias_dBc} dBc`,
  );

  findings.sort((a, b) => (a.grade === 'FAIL' ? 0 : 1) - (b.grade === 'FAIL' ? 0 : 1));
  const failCount = findings.filter((x) => x.grade === 'FAIL').length;
  const warnCount = findings.filter((x) => x.grade === 'WARN').length;

  const sections = [];

  // Family 1
  if (f.nonlinear) {
    const rows = f.nonlinear.results.map((r) => [
      esc(r.label),
      badge(r.grade),
      fmt(r.mean_aliasing_dBc, ' dBc'),
      fmt(r.worst_aliasing_dBc, ' dBc'),
      fmt(r.smpte_imd_dB, ' dB'),
      fmt(r.ccif_inband_fold_dB, ' dB'),
      `${fmt(r.H2_dBc)} / ${fmt(r.H3_dBc)} / ${fmt(r.H4_dBc)} / ${fmt(r.H5_dBc)}`,
      fmt(r.thd_pct, '%'),
      fmt(r.cpu_rt_pct, '%'),
    ]);
    sections.push(`
      <section id="fam-nonlinear" class="family-card">
        <h2>1. Nonlinear / Saturation</h2>
        <p class="desc">4s Log-Sweep (20 Hz -> 20 kHz) aliasing waterfalls, SMPTE (60 Hz + 7 kHz 4:1) &amp; CCIF (19 kHz + 20 kHz 1:1) IMD, and 1 kHz harmonic spectrum profile (H2–H5 dBc).</p>
        ${renderPlots(f.nonlinear.plots)}
        ${renderTable(['Primitive / Mode', 'Grade', 'Mean Alias', 'Peak Alias', 'SMPTE IMD', 'CCIF Fold', 'H2/H3/H4/H5 (dBc)', 'THD', 'CPU RT'], rows)}
        ${renderAuditionDeck(m.audition, 'nonlinear')}
      </section>`);
  }

  // Family 2
  if (f.reverb) {
    const rows = f.reverb.results.map((r) => [
      esc(r.label),
      badge(r.grade),
      `${fmt(r.rt60_broadband_s, 's')} / ${fmt(r.edt_broadband_s, 's')}`,
      `${fmt(r.octave_rt60_s['250'])} / ${fmt(r.octave_rt60_s['1000'])} / ${fmt(r.octave_rt60_s['4000'])}`,
      `${fmt(r.echo_density_late)} (${fmt(r.mixing_time_ms, ' ms')})`,
      `${fmt(r.stereo_corr_low)} / ${fmt(r.stereo_corr_mid)} / ${fmt(r.stereo_corr_high)}`,
      fmt(r.tail_modal_peak_to_med_dB, ' dB'),
      fmt(r.cpu_rt_pct, '%'),
    ]);
    sections.push(`
      <section id="fam-reverb" class="family-card">
        <h2>2. Reverbs &amp; Spaces</h2>
        <p class="desc">3.5s Impulse Response Schroeder EDC, octave-band RT60/EDT via <code>pyroomacoustics</code>, Abel &amp; Huang (2006) echo density buildup (20 ms Hann), band-split stereo decorrelation, and modal comb ringing.</p>
        ${renderPlots(f.reverb.plots)}
        ${renderTable(['Reverb / Space', 'Grade', 'RT60 / EDT', 'RT60 250/1k/4k (s)', 'Late eta (t_mix)', 'Stereo |r| L/M/H', 'Tail Modal Pk', 'CPU RT'], rows)}
        ${renderAuditionDeck(m.audition, 'reverb')}
      </section>`);
  }

  // Family 3
  if (f.filters) {
    const afRows = f.filters.analog.map((r) => [
      `${esc(r.topology)} (${r.oversample}x OS)`,
      badge(r.grade),
      `${fmt(r.fc10k_meas_Hz, ' Hz')} (${r.fc10k_err_pct >= 0 ? '+' : ''}${fmt(r.fc10k_err_pct, '%')})`,
      `${fmt(r.fc14k_meas_Hz, ' Hz')} (${r.fc14k_err_pct >= 0 ? '+' : ''}${fmt(r.fc14k_err_pct, '%')})`,
      `${fmt(r.res10k_peak_Hz, ' Hz')} (${r.res10k_tuning_err_cents >= 0 ? '+' : ''}${fmt(r.res10k_tuning_err_cents, ' ct')})`,
      fmt(r.res10k_peak_dB, ' dB'),
      fmt(r.cpu_rt_pct, '%'),
    ]);
    const eqRows = f.filters.eq8.map((r) => [
      `eq8 +6 dB Bell @ ${r.target_Hz} Hz (Q=2)`,
      badge(r.grade),
      fmt(r.peak_Hz, ' Hz'),
      fmt(r.peak_dB, ' dB'),
      fmt(r.max_nyquist_cramp_err_dB, ' dB'),
      fmt(r.upper_skirt_err_dB, ' dB'),
    ]);
    const mb = f.filters.multiband_split;
    sections.push(`
      <section id="fam-filters" class="family-card">
        <h2>3. Filters, EQs &amp; Crossovers</h2>
        <p class="desc">Impulse-response Bode magnitude/phase/group-delay, Nyquist cramping error at 10 kHz &amp; 14 kHz (1x vs 4x OS), <code>eq8</code> bilinear cramping, <code>multibandSplit</code> crossover flatness, and rapid cutoff modulation sweep spectrograms.</p>
        ${renderPlots(f.filters.plots)}
        <h3>analogFilter Topologies (1x OS vs 4x OS)</h3>
        ${renderTable(['Topology', 'Grade', 'fc @10 kHz', 'fc @14 kHz', 'Res=0.78 @10k Peak', 'Res Peak Gain', 'CPU RT'], afRows)}
        <h3>eq8 Bell Cramping vs Ideal Analog Prototype</h3>
        ${renderTable(['Band', 'Grade', 'Peak Freq', 'Peak Gain', 'Max Cramp Err', 'Upper Skirt Err'], eqRows)}
        <p class="note"><strong>resonator @10 kHz (Q=20):</strong> Peak at ${fmt(f.filters.resonator_10k_peak_Hz, ' Hz')} (${fmt(f.filters.resonator_10k_err_cents, ' ct')}) &nbsp;|&nbsp; <strong>multibandSplit (Low+Mid+High sum):</strong> ${badge(mb.grade)} max deviation ${fmt(mb.max_ripple_dB, ' dB')} (220 Hz: ${fmt(mb.gain_at_220Hz_dB, ' dB')}, 2800 Hz: ${fmt(mb.gain_at_2800Hz_dB, ' dB')})</p>
        ${renderAuditionDeck(m.audition, 'filters')}
      </section>`);
  }

  // Family 4
  if (f.dynamics) {
    const rows = f.dynamics.results.map((r) => [
      esc(r.label),
      badge(r.grade),
      fmt(r.empirical_ratio_m12_to_m3, ':1'),
      fmt(r.output_at_0dBFS_dB, ' dBFS'),
      fmt(r.attack_overshoot_dB, ' dB'),
      fmt(r.attack_hf_click_dB, ' dBFS'),
      fmt(r.isp_zone_sample_peak_dBFS, ' dBFS'),
      `<strong>${fmt(r.isp_zone_true_peak_dBTP, ' dBTP')}</strong>`,
      fmt(r.ffmpeg_burst_dBTP, ' dBTP'),
      fmt(r.cpu_rt_pct, '%'),
    ]);
    sections.push(`
      <section id="fam-dynamics" class="family-card">
        <h2>4. Dynamics</h2>
        <p class="desc">Static I/O transfer curve (-48 to 0 dBFS), stepped-burst attack/release envelope, 1 ms attack HF click check, and +${fmt(f.dynamics.stim_isp_dBTP)} dBTP inter-sample peak (ISP) stress test (cross-checked with <code>ffmpeg ebur128=peak=true</code>).</p>
        ${renderPlots(f.dynamics.plots)}
        ${renderTable(['Processor', 'Grade', 'Emp. Ratio', 'Out @0 dBFS', 'Atk Overshoot', 'Atk HF Click', 'ISP Sample Pk', 'ISP 4x True Pk', 'ffmpeg dBTP', 'CPU RT'], rows)}
        ${renderAuditionDeck(m.audition, 'dynamics')}
      </section>`);
  }

  // Family 5
  if (f.spectral) {
    const rows = f.spectral.pitch_processors.map((r) => [
      esc(r.label),
      badge(r.grade),
      fmt(r.neutral_latency_ms, ' ms'),
      fmt(r.neutral_zimtohrli_mos, ' / 5'),
      fmt(r.neutral_wave_corr),
      `${fmt(r.poly_hnr_up7_dB, ' dB')} (dry ${r.dry_poly_hnr_dB})`,
      `${fmt(r.break_crest_up7_dB, ' dB')} (dry ${r.dry_break_crest_dB})`,
      `${fmt(r.formant_env_dist_up7_dB, ' dB')} (${fmt(r.formant_f1_shift_up7_st, ' st')})`,
      fmt(r.cpu_rt_pct, '%'),
    ]);
    const sm = f.spectral.spectral_smear;
    const voc = f.spectral.vocoder;
    sections.push(`
      <section id="fam-spectral" class="family-card">
        <h2>5. Pitch / Time / Spectral</h2>
        <p class="desc">Neutral (0 st) transparency via Google <code>zimtohrli</code> perceptual MOS, polyphonic Cm9 chord HNR (+7 st), drum break transient crest factor retention, and multi-formant vocal envelope preservation.</p>
        ${renderPlots(f.spectral.plots)}
        ${renderTable(['Processor', 'Grade', 'Latency', '0st Zimtohrli MOS', '0st Corr', '+7st Poly HNR', '+7st Break Crest', '+7st Formant Dist (F1 shift)', 'CPU RT'], rows)}
        <p class="note"><strong>spectralSmear:</strong> 0-smear MOS ${fmt(sm.neutral_zimtohrli_mos)} (latency ${fmt(sm.neutral_latency_ms, ' ms')}), wet chord HNR ${fmt(sm.wet_chord_hnr_dB, ' dB')}, wet break crest ${fmt(sm.wet_break_crest_dB, ' dB')} &nbsp;|&nbsp; <strong>vocoder:</strong> 0st formant env dist ${fmt(voc.shift0_formant_env_dist_dB, ' dB')} (F1 shift ${fmt(voc.shift0_f1_shift_st, ' st')})</p>
        ${renderAuditionDeck(m.audition, 'spectral')}
      </section>`);
  }

  // Family 6
  if (f.synths) {
    const rows = f.synths.results.map((r) => [
      esc(r.label),
      badge(r.grade),
      fmt(r.max_abs_intonation_cents, ' ct'),
      fmt(r.mean_abs_intonation_cents, ' ct'),
      fmt(r.worst_high_note_alias_dBc, ' dBc'),
      fmt(r.mean_high_note_alias_dBc, ' dBc'),
      fmt(r.cpu_rt_pct, '%'),
    ]);
    sections.push(`
      <section id="fam-synths" class="family-card">
        <h2>6. Synths &amp; Physical Models</h2>
        <p class="desc">5-octave (C2–C7) MIDI sweep aliasing spectrograms (catching wavetable mipmap steps &amp; FM folding) and per-note pitch accuracy in cents across all 5 octaves.</p>
        ${renderPlots(f.synths.plots)}
        ${renderTable(['Synth / Model', 'Grade', 'Max Intonation Err', 'Mean Intonation Err', 'Worst High Alias', 'Mean High Alias', 'CPU RT'], rows)}
        ${renderAuditionDeck(m.audition, 'synths')}
      </section>`);
  }

  const findingsHtml = findings.length
    ? renderTable(
        ['Severity', 'Family', 'Primitive / Case', 'Diagnostic Evidence'],
        findings.map((x) => [badge(x.grade), esc(x.family), esc(x.name), esc(x.summary)]),
      )
    : '<p class="note">All benchmarked checks passed.</p>';

  const html = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Manifold v${esc(m.version)} — DSP Acoustic &amp; Psychoacoustic Lab Report</title>
<style>
  :root {
    --bg: #0b0e13;
    --surface: #131821;
    --surface2: #19202c;
    --border: #263142;
    --text: #e2e8f0;
    --muted: #94a3b8;
    --cyan: #38bdf8;
    --green: #34d399;
    --amber: #f59e0b;
    --red: #fb7185;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    background: var(--bg);
    color: var(--text);
    font-family: ui-sans-serif, system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
    line-height: 1.5;
  }
  header {
    position: sticky;
    top: 0;
    z-index: 20;
    background: rgba(11, 14, 19, 0.94);
    backdrop-filter: blur(8px);
    border-bottom: 1px solid var(--border);
    padding: 12px 24px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  header h1 { margin: 0; font-size: 1.1rem; letter-spacing: 0.01em; }
  .nav { display: flex; flex-wrap: wrap; gap: 8px; }
  .nav a {
    color: var(--muted);
    text-decoration: none;
    font-size: 0.84rem;
    padding: 4px 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--surface);
  }
  .nav a:hover { color: var(--text); border-color: var(--cyan); }
  main { max-width: 1480px; margin: 0 auto; padding: 20px 24px 64px; }
  .summary-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 12px;
    margin-bottom: 20px;
  }
  .kpi {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 12px 14px;
  }
  .kpi .k { font-size: 0.76rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.05em; }
  .kpi .v { font-size: 1.35rem; font-weight: 700; margin-top: 2px; }
  .family-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 20px;
    margin-bottom: 24px;
  }
  .family-card h2 { margin: 0 0 6px; font-size: 1.2rem; color: var(--cyan); }
  .family-card h3 { margin: 18px 0 8px; font-size: 0.98rem; color: var(--text); }
  .desc { margin: 0 0 14px; color: var(--muted); font-size: 0.9rem; }
  .note { color: var(--muted); font-size: 0.86rem; margin-top: 10px; }
  .plot-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(420px, 1fr));
    gap: 14px;
    margin-bottom: 16px;
  }
  .plot-card {
    margin: 0;
    background: #0e1116;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
  }
  .plot-card img {
    width: 100%;
    height: auto;
    display: block;
    cursor: zoom-in;
  }
  .plot-card figcaption {
    padding: 6px 10px;
    font-size: 0.78rem;
    color: var(--muted);
    border-top: 1px solid var(--border);
  }
  .hint { opacity: 0.65; }
  .table-wrap { overflow-x: auto; margin-top: 10px; }
  table { width: 100%; border-collapse: collapse; font-size: 0.83rem; }
  th, td {
    text-align: left;
    padding: 7px 10px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }
  th { color: var(--muted); font-weight: 600; background: var(--surface2); }
  tr:hover td { background: rgba(56, 189, 248, 0.04); }
  .badge {
    display: inline-block;
    padding: 2px 7px;
    border-radius: 3px;
    font-size: 0.72rem;
    font-weight: 700;
    letter-spacing: 0.04em;
  }
  .badge.pass { background: rgba(52, 211, 153, 0.16); color: var(--green); border: 1px solid rgba(52, 211, 153, 0.4); }
  .badge.warn { background: rgba(245, 158, 11, 0.16); color: var(--amber); border: 1px solid rgba(245, 158, 11, 0.4); }
  .badge.fail { background: rgba(251, 113, 133, 0.18); color: var(--red); border: 1px solid rgba(251, 113, 133, 0.45); }
  .badge.info { background: rgba(56, 189, 248, 0.14); color: var(--cyan); border: 1px solid rgba(56, 189, 248, 0.35); }
  .audition-section { margin-top: 18px; border-top: 1px solid var(--border); padding-top: 14px; }
  .audition-section h4 { margin: 0 0 10px; font-size: 0.9rem; color: var(--text); }
  .audio-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    gap: 10px;
  }
  .audio-card {
    background: var(--surface2);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 10px 12px;
  }
  .audio-card.playing { border-color: var(--cyan); box-shadow: 0 0 0 1px rgba(56, 189, 248, 0.35); }
  .audio-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; margin-bottom: 8px; flex-wrap: wrap; }
  .audio-title { font-weight: 600; font-size: 0.85rem; }
  .audio-meta { display: flex; gap: 4px; flex-wrap: wrap; }
  .pill {
    font-size: 0.72rem;
    color: var(--muted);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 3px;
    padding: 1px 6px;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }
  .audio-controls { display: flex; align-items: center; gap: 8px; }
  .btn {
    background: var(--cyan);
    color: #071018;
    border: none;
    border-radius: 4px;
    padding: 5px 12px;
    font-weight: 700;
    font-size: 0.78rem;
    cursor: pointer;
    min-width: 58px;
  }
  .btn:hover { filter: brightness(1.08); }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 4px; overflow: hidden; }
  .seg-btn {
    background: var(--bg);
    color: var(--muted);
    border: none;
    padding: 4px 8px;
    font-size: 0.75rem;
    cursor: pointer;
  }
  .seg-btn.active { background: #263449; color: var(--text); font-weight: 600; }
  .scrubber { flex: 1; accent-color: var(--cyan); cursor: pointer; }
  .time-readout { font-size: 0.74rem; color: var(--muted); font-family: ui-monospace, monospace; min-width: 68px; text-align: right; }
  #lightbox {
    display: none;
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.9);
    z-index: 100;
    align-items: center;
    justify-content: center;
    padding: 24px;
    cursor: zoom-out;
  }
  #lightbox.open { display: flex; }
  #lightbox img { max-width: 96vw; max-height: 92vh; border: 1px solid var(--border); border-radius: 6px; }
</style>
</head>
<body>
<header>
  <h1>Manifold v${esc(m.version)} — DSP Acoustic &amp; Psychoacoustic Bench</h1>
  <nav class="nav">
    <a href="#findings">Hit-List (${failCount} FAIL / ${warnCount} WARN)</a>
    <a href="#fam-nonlinear">1. Nonlinear</a>
    <a href="#fam-reverb">2. Reverbs</a>
    <a href="#fam-filters">3. Filters &amp; EQ</a>
    <a href="#fam-dynamics">4. Dynamics</a>
    <a href="#fam-spectral">5. Pitch / Spectral</a>
    <a href="#fam-synths">6. Synths</a>
  </nav>
</header>
<main>
  <div class="summary-grid">
    <div class="kpi"><div class="k">Engine Version</div><div class="v">v${esc(m.version)}</div></div>
    <div class="kpi"><div class="k">Sample Rate</div><div class="v">${esc(m.sampleRate)} Hz</div></div>
    <div class="kpi"><div class="k">Perceptual Engine</div><div class="v">${m.hasZimtohrli ? 'Zimtohrli + BS.1770' : 'BS.1770 + SciPy'}</div></div>
    <div class="kpi"><div class="k">FAIL Flags</div><div class="v" style="color:var(--red)">${failCount}</div></div>
    <div class="kpi"><div class="k">WARN Flags</div><div class="v" style="color:var(--amber)">${warnCount}</div></div>
    <div class="kpi"><div class="k">Audition Takes</div><div class="v">${(m.audition || []).length}</div></div>
  </div>

  <section id="findings" class="family-card">
    <h2>Ranked Automated Diagnostic Findings (FAIL &amp; WARN)</h2>
    <p class="desc">Sorted strictly by severity. Every flag links to its plot and LUFS-matched audio player below. Drum break source: <code>${esc(m.breakSource)}</code>.</p>
    ${findingsHtml}
  </section>

  ${sections.join('\n')}
</main>

<div id="lightbox" onclick="this.classList.remove('open')">
  <img id="lightbox-img" src="" alt="" />
</div>

<script>
// Single shared HTMLAudioElement enforces strict pause-competing-players & zero autoplay.
const sharedAudio = new Audio();
sharedAudio.preload = 'none';
let activeCard = null;

function fmtTime(sec) {
  if (!Number.isFinite(sec) || sec < 0) return '0:00';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return m + ':' + String(s).padStart(2, '0');
}

function stopActiveCard() {
  if (!activeCard) return;
  activeCard.classList.remove('playing');
  const btn = activeCard.querySelector('.play-btn');
  if (btn) btn.textContent = 'Play';
  activeCard = null;
}

function getCardSrc(card) {
  const mode = card.dataset.mode || 'wet';
  return mode === 'dry' && card.dataset.dry ? card.dataset.dry : card.dataset.wet;
}

function togglePlay(btn) {
  const card = btn.closest('.audio-card');
  if (activeCard === card && !sharedAudio.paused) {
    sharedAudio.pause();
    stopActiveCard();
    return;
  }
  const src = getCardSrc(card);
  if (activeCard !== card) {
    stopActiveCard();
    activeCard = card;
    sharedAudio.src = src;
    sharedAudio.currentTime = 0;
  } else if (!sharedAudio.src.endsWith(src)) {
    const t = sharedAudio.currentTime || 0;
    sharedAudio.src = src;
    sharedAudio.currentTime = t;
  }
  card.classList.add('playing');
  btn.textContent = 'Pause';
  sharedAudio.play().catch(() => stopActiveCard());
}

function switchMode(segBtn, mode) {
  const card = segBtn.closest('.audio-card');
  card.dataset.mode = mode;
  card.querySelectorAll('.seg-btn').forEach((b) => b.classList.toggle('active', b.dataset.target === mode));
  if (activeCard === card) {
    const wasPlaying = !sharedAudio.paused;
    const t = sharedAudio.currentTime || 0;
    sharedAudio.src = getCardSrc(card);
    sharedAudio.addEventListener('loadedmetadata', () => {
      sharedAudio.currentTime = Math.min(t, sharedAudio.duration || t);
      if (wasPlaying) sharedAudio.play().catch(() => stopActiveCard());
    }, { once: true });
  }
}

function seekAudio(slider) {
  const card = slider.closest('.audio-card');
  if (activeCard === card && Number.isFinite(sharedAudio.duration) && sharedAudio.duration > 0) {
    sharedAudio.currentTime = (Number(slider.value) / 1000) * sharedAudio.duration;
  }
}

sharedAudio.addEventListener('timeupdate', () => {
  if (!activeCard) return;
  const dur = sharedAudio.duration || 0;
  const cur = sharedAudio.currentTime || 0;
  const scrub = activeCard.querySelector('.scrubber');
  const readout = activeCard.querySelector('.time-readout');
  if (scrub && dur > 0) scrub.value = Math.round((cur / dur) * 1000);
  if (readout) readout.textContent = fmtTime(cur) + ' / ' + fmtTime(dur);
});

sharedAudio.addEventListener('ended', () => {
  if (activeCard) {
    const scrub = activeCard.querySelector('.scrubber');
    if (scrub) scrub.value = 0;
  }
  stopActiveCard();
});

function openLightbox(src, alt) {
  const lb = document.getElementById('lightbox');
  const img = document.getElementById('lightbox-img');
  img.src = src;
  img.alt = alt;
  lb.classList.add('open');
}
</script>
</body>
</html>
`;

  const htmlPath = path.join(outDir, 'index.html');
  fs.writeFileSync(htmlPath, html);
  console.log(`Standalone HTML report written to ${htmlPath}`);
  return htmlPath;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const idx = process.argv.indexOf('--out');
  if (idx < 0 || !process.argv[idx + 1]) {
    console.error('Usage: node scripts/dsp-bench/build-report.mjs --out <dir>');
    process.exit(2);
  }
  buildHtmlReport(process.argv[idx + 1]);
}
