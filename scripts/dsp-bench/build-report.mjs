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

  const hasCompareHtml = fs.existsSync(path.join(outDir, 'compare.html'));
  const blindAuditionJson = JSON.stringify(
    (m.audition || []).map((item) => ({
      key: item.key,
      family: item.family,
      stimulus: item.stimulus || 'mix',
      label: item.label,
      wetAudio: item.wetAudio,
      dryAudio: item.dryAudio || '',
      isRef: String(item.key || '').includes('ref_') || String(item.label || '').includes('[REF]'),
    })),
  ).replaceAll('<', '\\u003c');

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
  .blind-toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-bottom: 14px; }
  .blind-toolbar select {
    background: var(--surface2);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 10px;
    font-size: 0.82rem;
  }
  .btn-secondary {
    background: var(--surface2);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 12px;
    font-weight: 600;
    font-size: 0.78rem;
    cursor: pointer;
  }
  .btn-secondary:hover { border-color: var(--cyan); }
  .blind-stage {
    background: var(--surface2);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 14px 16px;
  }
  .blind-brief {
    background: rgba(56, 189, 248, 0.08);
    border: 1px solid rgba(56, 189, 248, 0.28);
    border-radius: 5px;
    padding: 9px 12px;
    margin: 8px 0 12px;
    font-size: 0.83rem;
    color: var(--text);
  }
  .blind-brief strong { color: var(--cyan); }
  .blind-brief .sub { display: block; margin-top: 3px; font-size: 0.78rem; color: var(--muted); }
  .blind-row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 10px; }
  .blind-vote { display: flex; flex-direction: column; gap: 8px; margin-top: 14px; padding-top: 12px; border-top: 1px solid var(--border); }
  .blind-scale-head { display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 0.8rem; }
  .blind-scale-readout { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 700; color: var(--cyan); }
  .blind-slider-wrap { display: flex; align-items: center; gap: 10px; }
  .blind-slider-wrap .end-lbl { font-size: 0.76rem; color: var(--muted); min-width: 72px; font-weight: 600; }
  .blind-slider-wrap .end-lbl.right { text-align: right; }
  .blind-slider { flex: 1; accent-color: var(--cyan); cursor: pointer; height: 22px; }
  .blind-ticks { display: flex; justify-content: space-between; gap: 4px; padding: 0 82px; }
  .blind-tick {
    background: var(--bg);
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: 3px;
    padding: 2px 6px;
    font-size: 0.7rem;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    cursor: pointer;
  }
  .blind-tick:hover { color: var(--text); border-color: var(--cyan); }
  .blind-tick.active { background: var(--cyan); color: #071018; border-color: var(--cyan); font-weight: 700; }
  .blind-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 4px; }
  .blind-scorecard { margin-top: 14px; }
  .blind-cal {
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 10px 12px;
    margin-bottom: 10px;
    font-size: 0.82rem;
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: center;
  }
</style>
</head>
<body>
<header>
  <h1>Manifold v${esc(m.version)} — DSP Acoustic &amp; Psychoacoustic Bench</h1>
  <nav class="nav">
    <a href="#findings">Hit-List (${failCount} FAIL / ${warnCount} WARN)</a>
    <a href="#blind-ab">Blind A/B Lab</a>
    ${hasCompareHtml ? '<a href="compare.html">Diff vs Baseline</a>' : ''}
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

  <section id="blind-ab" class="family-card">
    <h2>Blind A/B CMOS Scale Lab (LUFS-Matched, Hidden Null Controls)</h2>
    <p class="desc">Compares same-stimulus takes at matched -16 LUFS with randomized Take A / Take B assignment, instant timestamp-locked switching (keys <code>A</code>, <code>B</code>, <code>Space</code>), a continuous bipolar preference scale (<code>-3.0</code> to <code>+3.0</code>), and hidden identical control pairs (<code>A == B</code>) to measure your perceptual noise floor and guard against false positives.</p>
    <div class="blind-toolbar">
      <select id="blind-group" onchange="blindSelectGroup()"></select>
      <button type="button" class="btn-secondary" onclick="blindReshuffle()">New Shuffle</button>
      <button type="button" class="btn-secondary" onclick="blindPrev()">Prev</button>
      <button type="button" class="btn-secondary" onclick="blindNext()">Next</button>
      <button type="button" class="btn" id="blind-reveal-btn" onclick="blindToggleReveal()">Reveal This Group</button>
      <span class="pill" id="blind-progress">Pair 0 / 0</span>
      <span class="pill" id="blind-save-pill">Auto-save ready</span>
    </div>
    <div class="blind-stage" id="blind-stage">
      <div class="audio-head">
        <div class="audio-title" id="blind-pair-title">Select a stimulus group to begin</div>
        <div class="audio-meta"><span class="pill" id="blind-status">Labels hidden (includes hidden identical controls)</span></div>
      </div>
      <div class="blind-brief" id="blind-brief"></div>
      <div class="blind-row">
        <button type="button" class="btn" id="blind-play-btn" onclick="blindTogglePlay()">Play</button>
        <div class="seg">
          <button type="button" class="seg-btn active" id="blind-btn-a" onclick="blindSwitchSide('A')">Take A (A)</button>
          <button type="button" class="seg-btn" id="blind-btn-b" onclick="blindSwitchSide('B')">Take B (B)</button>
          <button type="button" class="seg-btn" id="blind-btn-ref" onclick="blindSwitchSide('REF')">Dry Ref (R)</button>
        </div>
        <input type="range" class="scrubber" id="blind-scrubber" min="0" max="1000" value="0" oninput="blindSeek(this)" />
        <span class="time-readout" id="blind-time">0:00 / 0:00</span>
      </div>
      <div class="blind-vote">
        <div class="blind-scale-head">
          <span>Continuous Preference Rating (CMOS Scale)</span>
          <span class="blind-scale-readout" id="blind-scale-readout">Unrated (move slider or click a tick)</span>
        </div>
        <div class="blind-slider-wrap">
          <span class="end-lbl">Strong A (-3)</span>
          <input type="range" class="blind-slider" id="blind-slider" min="-30" max="30" step="1" value="0" oninput="blindRateFromSlider(this.value)" />
          <span class="end-lbl right">Strong B (+3)</span>
        </div>
        <div class="blind-ticks" id="blind-ticks">
          <button type="button" class="blind-tick" data-val="-3" onclick="blindRateExact(-3)">-3 Strong A</button>
          <button type="button" class="blind-tick" data-val="-2" onclick="blindRateExact(-2)">-2 Clear A</button>
          <button type="button" class="blind-tick" data-val="-1" onclick="blindRateExact(-1)">-1 Slight A</button>
          <button type="button" class="blind-tick" data-val="-0.5" onclick="blindRateExact(-0.5)">-0.5 Hunch A</button>
          <button type="button" class="blind-tick" data-val="0" onclick="blindRateExact(0)">0 Identical</button>
          <button type="button" class="blind-tick" data-val="0.5" onclick="blindRateExact(0.5)">+0.5 Hunch B</button>
          <button type="button" class="blind-tick" data-val="1" onclick="blindRateExact(1)">+1 Slight B</button>
          <button type="button" class="blind-tick" data-val="2" onclick="blindRateExact(2)">+2 Clear B</button>
          <button type="button" class="blind-tick" data-val="3" onclick="blindRateExact(3)">+3 Strong B</button>
        </div>
        <div class="blind-actions">
          <button type="button" class="btn-secondary" onclick="blindClearRating()">Clear Rating</button>
          <button type="button" class="btn" onclick="blindNext()">Next Pair (commits 0 if played)</button>
        </div>
      </div>
    </div>
    <div class="blind-scorecard" id="blind-scorecard"></div>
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
  if (typeof blindStop === 'function') blindStop();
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
  if (typeof blindStop === 'function') blindStop(false);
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

// --- Standalone Blind A/B Shuffle Engine (zero external deps, zero emoji) ---
const BLIND_ITEMS = ${blindAuditionJson};
const blindState = {
  groups: new Map(),
  savedGroups: {},
  groupKey: '',
  pairs: [],
  idx: 0,
  side: 'A',
  active: false,
  revealed: false,
};

function setSaveStatus(text) {
  const el = document.getElementById('blind-save-pill');
  if (el) el.textContent = text;
}

function shuffleInPlace(arr) {
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [arr[i], arr[j]] = [arr[j], arr[i]];
  }
  return arr;
}

const BLIND_BRIEFS = {
  'spectral :: vowel': {
    task: 'Pitch-shifted +7 st vocal phrase (compare against Dry Ref)',
    listen: 'Listen for natural vocal-tract tone (no chipmunk squeeze or hollow nasal coloration), smooth sustained vowels, and clean pitch stability without warble.',
  },
  'spectral :: chords': {
    task: 'Pitch-shifted +7 st polyphonic Cm9 chords (compare against Dry Ref)',
    listen: 'Listen for clean chord separation and harmonic clarity -- penalize metallic phasiness, watery comb wash, or gritty modulation artifacts.',
  },
  'spectral :: break': {
    task: 'Pitch-shifted +7 st drum break (compare against Dry Ref)',
    listen: 'Listen for punchy kick/snare attack transients -- penalize pre-echo flamming, double-hits, or smeared soft attacks.',
  },
  'reverb :: break': {
    task: 'Reverb space on a dry drum break (matched -16 LUFS)',
    listen: 'Listen for smooth, dense, natural tail decay (no metallic comb ringing or flutter echo), convincing stereo width, and clean separation around the snare hit.',
  },
  'reverb :: chords': {
    task: 'Reverb space on polyphonic chords (matched -16 LUFS)',
    listen: 'Listen for lush harmonic bloom, balanced frequency decay (warm highs without harsh fizz or muddy buildup), and wide stereo envelopment.',
  },
  'nonlinear :: wavefolder (chords)': {
    task: 'West-Coast Buchla wavefolder anti-aliasing (1x vs 4x OS, matched -16 LUFS)',
    listen: 'Same wavefolder at different oversampling rates. Listen for clean upper harmonics vs metallic aliasing grit or inharmonic roughness on sustained chords.',
  },
  'nonlinear :: saturation (chords)': {
    task: 'Warm saturation / distortion on polyphonic chords (matched -16 LUFS)',
    listen: 'Listen for musical harmonic warmth and body without harsh digital aliasing fizz or intermodulation mud.',
  },
  'nonlinear :: chords': {
    task: 'Driven saturation / wavefolding on polyphonic chords (matched -16 LUFS)',
    listen: 'Listen for warm, musical harmonic richness -- penalize gritty inharmonic aliasing, brittle upper-mid fizz, or intermodulation mud on sustained chords.',
  },
  'nonlinear :: break': {
    task: 'Driven saturation / clipping on a drum break (matched -16 LUFS)',
    listen: 'Listen for punch, weight, and smooth transient rounding -- penalize harsh digital crackle, aliasing spit on hi-hats, or squashed lifeless transients.',
  },
  'filters :: sweep': {
    task: 'Rapid resonant filter cutoff sweep',
    listen: 'Listen for smooth analog-like sweep motion (no zipper stepping), musical resonant peak character, and clean open highs without digital Nyquist dullness.',
  },
  'filters :: chords': {
    task: 'Filtered / EQed chords (compare against Dry Ref)',
    listen: 'Listen for natural tonal shaping, smooth resonance without harsh spikes, and clean high-frequency air.',
  },
  'dynamics :: break': {
    task: 'Dynamics compression / limiting on a drum break (compare against Dry Ref)',
    listen: 'Listen for tight punch and controlled peaks -- penalize attack clicks, harsh ceiling clipping, or unnatural pumping.',
  },
  'synths :: chords': {
    task: 'Synthesizer / physical-model tone quality across registers',
    listen: 'Listen for clean upper-octave harmonics without aliasing whistles/birdies, solid tuning, and natural timbre.',
  },
};

function getBlindBrief(groupKey) {
  if (BLIND_BRIEFS[groupKey]) return BLIND_BRIEFS[groupKey];
  const [fam, stim] = String(groupKey || '').split(' :: ');
  return {
    task: 'Comparing two processors on ' + (stim || 'matched audio') + ' (' + (fam || 'DSP') + ')',
    listen: 'Switch between Take A, Take B, and Dry Ref at the same timestamp. Rate which sounds cleaner, more natural, and freer of digital artifacts (0 if indistinguishable).',
  };
}

function describeRating(score) {
  if (score === null || score === undefined) return 'Unrated (play & move slider, or Next commits 0)';
  const a = Math.abs(score);
  const side = score < 0 ? 'Take A' : 'Take B';
  const sign = score > 0 ? '+' : '';
  const num = sign + score.toFixed(1);
  if (a < 0.15) return '0.0 -- Indistinguishable / Identical';
  if (a < 0.75) return num + ' -- Barely perceptible hunch toward ' + side;
  if (a < 1.55) return num + ' -- Slight preference for ' + side;
  if (a < 2.45) return num + ' -- Clear preference for ' + side;
  return num + ' -- Strong / unmistakable preference for ' + side;
}

function classifyBlindGroup(item) {
  const k = String(item.key || '').toLowerCase();
  // Keep blind pools strictly apples-to-apples (exclude non-comparable FX types from
  // pitch-fidelity and natural-reverb blind groups; they remain in the main Audition deck).
  if (item.family === 'spectral') {
    if (k.includes('vocoder_0') || k.includes('granulator') || k.includes('spectral_smear')) {
      return null;
    }
  }
  if (item.family === 'reverb' && k.includes('shimmer')) {
    return null;
  }
  if (item.family === 'nonlinear' && item.stimulus === 'chords') {
    if (k.includes('wavefolder')) return 'nonlinear :: wavefolder (chords)';
    return 'nonlinear :: saturation (chords)';
  }
  return item.family + ' :: ' + item.stimulus;
}

function computeScorecardStats(pairs) {
  const ratedNulls = pairs.filter((p) => p.isNull && p.score !== null);
  const nullMax = ratedNulls.length ? Math.max(...ratedNulls.map((p) => Math.abs(p.score))) : 0;
  const nullRms = ratedNulls.length
    ? Math.sqrt(ratedNulls.reduce((s, p) => s + p.score * p.score, 0) / ratedNulls.length)
    : 0;
  const noiseFloor = ratedNulls.length ? Math.max(0.35, nullMax) : 0.5;

  const stats = new Map();
  const addStat = (label, delta, aboveFloor) => {
    if (!stats.has(label)) stats.set(label, { sum: 0, n: 0, clearWins: 0, clearLosses: 0 });
    const s = stats.get(label);
    s.sum += delta;
    s.n += 1;
    if (aboveFloor && delta > 0) s.clearWins += 1;
    if (aboveFloor && delta < 0) s.clearLosses += 1;
  };

  for (const p of pairs) {
    if (p.score === null || p.isNull) continue;
    const aboveFloor = Math.abs(p.score) > noiseFloor;
    addStat(p.a.label, -p.score, aboveFloor);
    addStat(p.b.label, +p.score, aboveFloor);
  }

  const summary = [...stats.entries()]
    .map(([label, s]) => ({
      label,
      meanCmos: Number((s.sum / s.n).toFixed(3)),
      clearWins: s.clearWins,
      clearLosses: s.clearLosses,
      comparisons: s.n,
    }))
    .sort((x, y) => y.meanCmos - x.meanCmos);

  return {
    calibration: {
      ratedNulls: ratedNulls.length,
      nullMax: Number(nullMax.toFixed(2)),
      nullRms: Number(nullRms.toFixed(3)),
      noiseFloor: Number(noiseFloor.toFixed(2)),
    },
    summary,
  };
}

let persistTimer = null;
function persistBlindSession(immediate = false) {
  if (!blindState.groupKey || !blindState.pairs.length) return;
  const { calibration, summary } = computeScorecardStats(blindState.pairs);
  const payload = {
    groupKey: blindState.groupKey,
    revealed: blindState.revealed,
    calibration,
    summary,
    pairs: blindState.pairs.map((p) => ({
      aKey: p.a.key,
      aLabel: p.a.label,
      bKey: p.b.key,
      bLabel: p.b.label,
      isNull: Boolean(p.isNull),
      played: Boolean(p.played),
      score: p.score,
    })),
  };
  blindState.savedGroups[blindState.groupKey] = payload;
  try {
    localStorage.setItem('manifold_blind_results_v1', JSON.stringify(blindState.savedGroups));
  } catch {
    // Ignore private-mode storage errors
  }
  updateBlindGroupLabels();

  const flush = () => {
    setSaveStatus('Saving...');
    fetch('/api/blind-results', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    })
      .then((r) => {
        setSaveStatus(r.ok ? 'Saved to disk' : 'Saved locally');
      })
      .catch(() => {
        setSaveStatus('Saved locally');
      });
  };
  if (persistTimer) clearTimeout(persistTimer);
  if (immediate) flush();
  else persistTimer = setTimeout(flush, 180);
}

function updateBlindGroupLabels() {
  const sel = document.getElementById('blind-group');
  if (!sel) return;
  for (const opt of sel.options) {
    const k = opt.value;
    const list = blindState.groups.get(k) || [];
    const refs = list.filter((x) => x.isRef).length;
    const saved = blindState.savedGroups[k];
    const rated = saved ? (saved.pairs || []).filter((p) => p.score !== null).length : 0;
    const total = saved ? (saved.pairs || []).length : 0;
    const suffix = total ? ' [' + rated + '/' + total + ' rated]' : '';
    opt.textContent = k + ' (' + list.length + ' takes' + (refs ? ', ' + refs + ' ref' : '') + ')' + suffix;
  }
}

function restoreSavedPairs(groupKey) {
  const saved = blindState.savedGroups[groupKey];
  if (!saved || !Array.isArray(saved.pairs) || !saved.pairs.length) return false;
  const byKey = new Map(BLIND_ITEMS.map((x) => [x.key, x]));
  const restored = [];
  for (const sp of saved.pairs) {
    const a = byKey.get(sp.aKey);
    const b = byKey.get(sp.bKey);
    if (!a || !b) return false;
    restored.push({
      a,
      b,
      isNull: Boolean(sp.isNull),
      played: Boolean(sp.played || sp.score !== null),
      score: typeof sp.score === 'number' ? sp.score : null,
    });
  }
  blindState.pairs = restored;
  blindState.revealed = Boolean(saved.revealed);
  blindState.idx = 0;
  blindState.side = 'A';
  blindStop(true);
  blindRender();
  return true;
}

async function buildBlindGroups() {
  const map = new Map();
  for (const item of BLIND_ITEMS) {
    const gKey = classifyBlindGroup(item);
    if (!gKey) continue;
    if (!map.has(gKey)) map.set(gKey, []);
    map.get(gKey).push(item);
  }
  for (const [k, list] of map.entries()) {
    if (list.length < 2) map.delete(k);
  }
  blindState.groups = map;

  // Load persisted results from server first, fallback to localStorage.
  try {
    const r = await fetch('/api/blind-results', { cache: 'no-store' });
    if (r.ok) {
      const data = await r.json();
      if (data && data.groups) blindState.savedGroups = data.groups;
      setSaveStatus('Connected to disk store');
    }
  } catch {
    try {
      const raw = localStorage.getItem('manifold_blind_results_v1');
      if (raw) blindState.savedGroups = JSON.parse(raw);
      setSaveStatus('Local browser store');
    } catch {
      // Ignore
    }
  }

  const sel = document.getElementById('blind-group');
  if (!sel) return;
  sel.innerHTML = '';
  for (const k of map.keys()) {
    const opt = document.createElement('option');
    opt.value = k;
    sel.appendChild(opt);
  }
  updateBlindGroupLabels();

  if (map.size > 0) {
    // Prefer an uncompleted group with an external reference (e.g., spectral :: vowel or reverb :: break).
    const keys = [...map.keys()];
    const preferred =
      keys.find((k) => k === 'spectral :: vowel') ||
      keys.find((k) => (map.get(k) || []).some((x) => x.isRef)) ||
      keys[0];
    blindState.groupKey = preferred;
    sel.value = blindState.groupKey;
    if (!restoreSavedPairs(blindState.groupKey)) {
      blindBuildPairs();
    }
  }
}

function blindBuildPairs() {
  const list = blindState.groups.get(blindState.groupKey) || [];
  const refs = list.filter((x) => x.isRef);
  const mf = list.filter((x) => !x.isRef);
  const rawPairs = [];
  // Prioritize Manifold vs Reference head-to-head pairs first.
  for (const r of refs) {
    for (const m of mf) rawPairs.push({ x: m, y: r, isNull: false });
  }
  // Then include Manifold-vs-Manifold comparisons (capped so sessions stay brisk).
  const intra = [];
  for (let i = 0; i < mf.length; i++) {
    for (let j = i + 1; j < mf.length; j++) intra.push({ x: mf[i], y: mf[j], isNull: false });
  }
  shuffleInPlace(intra);
  for (const p of intra.slice(0, Math.max(4, 8 - rawPairs.length))) rawPairs.push(p);

  // Inject ~22% hidden null-control pairs (identical audio on A and B) so the scorecard
  // calibrates the listener's false-positive noise floor on this stimulus.
  const nullCount = Math.max(2, Math.round(rawPairs.length * 0.22));
  const pool = shuffleInPlace([...list]);
  for (let i = 0; i < nullCount && pool.length > 0; i++) {
    const item = pool[i % pool.length];
    rawPairs.push({ x: item, y: item, isNull: true });
  }
  shuffleInPlace(rawPairs);

  blindState.pairs = rawPairs.map(({ x, y, isNull }) => {
    const flip = Math.random() < 0.5;
    return { a: flip ? y : x, b: flip ? x : y, isNull, played: false, score: null };
  });
  blindState.idx = 0;
  blindState.side = 'A';
  blindState.revealed = false;
  blindStop(true);
  blindRender();
}

function blindSelectGroup() {
  const sel = document.getElementById('blind-group');
  if (!sel) return;
  blindState.groupKey = sel.value;
  if (!restoreSavedPairs(blindState.groupKey)) {
    blindBuildPairs();
  }
}

function blindReshuffle() {
  delete blindState.savedGroups[blindState.groupKey];
  fetch('/api/blind-results?group=' + encodeURIComponent(blindState.groupKey), { method: 'DELETE' }).catch(() => {});
  blindBuildPairs();
  updateBlindGroupLabels();
}

const blindAudio = {
  ctx: null,
  buffers: new Map(),
  pending: new Map(),
  sources: null,
  gains: null,
  startCtxTime: 0,
  offset: 0,
  duration: 0,
  rafId: 0,
  playToken: 0,
};

function ensureBlindAudioCtx() {
  if (!blindAudio.ctx) {
    const Ctx = window.AudioContext || window.webkitAudioContext;
    blindAudio.ctx = new Ctx();
  }
  if (blindAudio.ctx.state === 'suspended') {
    blindAudio.ctx.resume().catch(() => {});
  }
  return blindAudio.ctx;
}

function loadBlindBuffer(url) {
  if (!url) return Promise.resolve(null);
  if (blindAudio.buffers.has(url)) return Promise.resolve(blindAudio.buffers.get(url));
  if (blindAudio.pending.has(url)) return blindAudio.pending.get(url);
  const ctx = ensureBlindAudioCtx();
  const p = fetch(url)
    .then((r) => {
      if (!r.ok) throw new Error('HTTP ' + r.status);
      return r.arrayBuffer();
    })
    .then((ab) => ctx.decodeAudioData(ab))
    .then((buf) => {
      blindAudio.buffers.set(url, buf);
      blindAudio.pending.delete(url);
      return buf;
    })
    .catch((err) => {
      blindAudio.pending.delete(url);
      throw err;
    });
  blindAudio.pending.set(url, p);
  return p;
}

function blindCurrentOffset() {
  if (blindState.active && blindAudio.ctx && blindAudio.sources) {
    const elapsed = Math.max(0, blindAudio.ctx.currentTime - blindAudio.startCtxTime);
    return Math.min(blindAudio.duration || elapsed, blindAudio.offset + elapsed);
  }
  return blindAudio.offset;
}

function blindTearDownSources() {
  if (blindAudio.rafId) {
    cancelAnimationFrame(blindAudio.rafId);
    blindAudio.rafId = 0;
  }
  if (blindAudio.sources) {
    for (const s of Object.values(blindAudio.sources)) {
      if (!s) continue;
      try {
        s.onended = null;
        s.stop();
      } catch {
        // Ignore already-stopped nodes
      }
      try {
        s.disconnect();
      } catch {
        // Ignore
      }
    }
    blindAudio.sources = null;
  }
  if (blindAudio.gains) {
    for (const g of Object.values(blindAudio.gains)) {
      if (!g) continue;
      try {
        g.disconnect();
      } catch {
        // Ignore
      }
    }
    blindAudio.gains = null;
  }
}

function blindApplyGains(side, immediate = false) {
  if (!blindAudio.gains || !blindAudio.ctx) return;
  const now = blindAudio.ctx.currentTime;
  const ramp = immediate ? 0.001 : 0.006;
  for (const key of ['A', 'B', 'REF']) {
    const g = blindAudio.gains[key];
    if (!g) continue;
    const target = key === side ? 1.0 : 0.0;
    g.gain.cancelScheduledValues(now);
    g.gain.setValueAtTime(g.gain.value, now);
    g.gain.linearRampToValueAtTime(target, now + ramp);
  }
}

function blindUpdateTimeUi(cur, dur) {
  const scrub = document.getElementById('blind-scrubber');
  const readout = document.getElementById('blind-time');
  if (scrub) scrub.value = dur > 0 ? Math.round((cur / dur) * 1000) : 0;
  if (readout) readout.textContent = fmtTime(cur) + ' / ' + fmtTime(dur);
}

function blindTickUi() {
  if (!blindState.active || !blindAudio.sources) return;
  const cur = blindCurrentOffset();
  const dur = blindAudio.duration || 0;
  blindUpdateTimeUi(cur, dur);
  if (dur > 0 && cur >= dur - 0.005) {
    blindStop(true);
    return;
  }
  blindAudio.rafId = requestAnimationFrame(blindTickUi);
}

function blindStop(resetPosition = false) {
  blindAudio.playToken += 1;
  if (blindState.active && blindAudio.sources) {
    blindAudio.offset = resetPosition ? 0 : blindCurrentOffset();
  } else if (resetPosition) {
    blindAudio.offset = 0;
  }
  blindTearDownSources();
  blindState.active = false;
  if (resetPosition) {
    blindUpdateTimeUi(0, blindAudio.duration || 0);
  }
  const btn = document.getElementById('blind-play-btn');
  if (btn) btn.textContent = 'Play';
}

function blindCurrentPair() {
  return blindState.pairs[blindState.idx] || null;
}

function blindCurrentSrc(pair, side) {
  if (!pair) return '';
  if (side === 'REF') return pair.a.dryAudio || pair.b.dryAudio || pair.a.wetAudio;
  return side === 'A' ? pair.a.wetAudio : pair.b.wetAudio;
}

function blindStartAt(offsetSec) {
  const pair = blindCurrentPair();
  if (!pair) return;
  stopActiveCard();
  blindTearDownSources();
  const token = ++blindAudio.playToken;
  const ctx = ensureBlindAudioCtx();
  const urls = {
    A: blindCurrentSrc(pair, 'A'),
    B: blindCurrentSrc(pair, 'B'),
    REF: pair.a.dryAudio || pair.b.dryAudio ? blindCurrentSrc(pair, 'REF') : '',
  };
  pair.played = true;
  blindState.active = true;
  const playBtn = document.getElementById('blind-play-btn');
  if (playBtn) playBtn.textContent = 'Loading...';

  Promise.all([loadBlindBuffer(urls.A), loadBlindBuffer(urls.B), loadBlindBuffer(urls.REF)])
    .then(([bufA, bufB, bufRef]) => {
      if (token !== blindAudio.playToken || !blindState.active) return;
      const bufs = { A: bufA, B: bufB, REF: bufRef };
      const dur = Math.max(bufA ? bufA.duration : 0, bufB ? bufB.duration : 0);
      blindAudio.duration = dur;
      const startOff = dur > 0 && offsetSec >= dur - 0.02 ? 0 : Math.max(0, offsetSec);
      blindAudio.offset = startOff;
      blindAudio.startCtxTime = ctx.currentTime + 0.01;
      const sources = {};
      const gains = {};
      for (const key of ['A', 'B', 'REF']) {
        const b = bufs[key];
        if (!b) continue;
        const src = ctx.createBufferSource();
        src.buffer = b;
        const g = ctx.createGain();
        g.gain.setValueAtTime(key === blindState.side ? 1.0 : 0.0, blindAudio.startCtxTime);
        src.connect(g);
        g.connect(ctx.destination);
        if (startOff < b.duration) {
          src.start(blindAudio.startCtxTime, startOff);
        }
        sources[key] = src;
        gains[key] = g;
      }
      blindAudio.sources = sources;
      blindAudio.gains = gains;
      if (playBtn) playBtn.textContent = 'Pause';
      blindTickUi();
    })
    .catch(() => {
      if (token === blindAudio.playToken) blindStop(false);
    });
}

function blindTogglePlay() {
  const pair = blindCurrentPair();
  if (!pair) return;
  if (blindState.active) {
    blindStop(false);
    return;
  }
  blindStartAt(blindAudio.offset);
}

function blindSwitchSide(side) {
  const pair = blindCurrentPair();
  if (!pair) return;
  if (side === 'REF' && !(pair.a.dryAudio || pair.b.dryAudio)) return;
  pair.played = true;
  blindState.side = side;
  document.getElementById('blind-btn-a').classList.toggle('active', side === 'A');
  document.getElementById('blind-btn-b').classList.toggle('active', side === 'B');
  const refBtn = document.getElementById('blind-btn-ref');
  if (refBtn) refBtn.classList.toggle('active', side === 'REF');
  if (blindState.active && blindAudio.gains) {
    blindApplyGains(side, false);
  }
}

function blindSeek(slider) {
  const dur = blindAudio.duration || 0;
  if (dur <= 0) return;
  const nextOff = (Number(slider.value) / 1000) * dur;
  blindAudio.offset = nextOff;
  blindUpdateTimeUi(nextOff, dur);
  if (blindState.active) {
    blindStartAt(nextOff);
  }
}

function blindRateFromSlider(rawVal) {
  const pair = blindCurrentPair();
  if (!pair) return;
  pair.played = true;
  pair.score = Math.round(Number(rawVal)) / 10;
  blindRender();
  persistBlindSession(false);
}

function blindRateExact(val) {
  const pair = blindCurrentPair();
  if (!pair) return;
  pair.played = true;
  pair.score = Number(val);
  blindRender();
  persistBlindSession(true);
}

function blindClearRating() {
  const pair = blindCurrentPair();
  if (!pair) return;
  pair.score = null;
  blindRender();
  persistBlindSession(true);
}

function blindAutoCommitZeroIfPlayed() {
  const pair = blindCurrentPair();
  if (pair && pair.played && pair.score === null) {
    pair.score = 0;
    persistBlindSession(true);
  }
}

function blindPrev() {
  if (!blindState.pairs.length) return;
  blindAutoCommitZeroIfPlayed();
  blindStop(true);
  blindState.idx = (blindState.idx - 1 + blindState.pairs.length) % blindState.pairs.length;
  blindState.side = 'A';
  blindRender();
}

function blindNext() {
  if (!blindState.pairs.length) return;
  blindAutoCommitZeroIfPlayed();
  blindStop(true);
  blindState.idx = (blindState.idx + 1) % blindState.pairs.length;
  blindState.side = 'A';
  blindRender();
}

function blindToggleReveal() {
  blindAutoCommitZeroIfPlayed();
  blindState.revealed = !blindState.revealed;
  blindRender();
  persistBlindSession(true);
}

function blindRender() {
  const total = blindState.pairs.length;
  const pair = blindCurrentPair();
  const ratedCount = blindState.pairs.filter((p) => p.score !== null).length;
  document.getElementById('blind-progress').textContent =
    'Pair ' + (total ? blindState.idx + 1 : 0) + ' / ' + total + ' (' + ratedCount + ' rated)';
  document.getElementById('blind-btn-a').classList.toggle('active', blindState.side === 'A');
  document.getElementById('blind-btn-b').classList.toggle('active', blindState.side === 'B');
  const refBtn = document.getElementById('blind-btn-ref');
  const hasDry = Boolean(pair && (pair.a.dryAudio || pair.b.dryAudio));
  if (refBtn) {
    refBtn.style.display = hasDry ? '' : 'none';
    refBtn.classList.toggle('active', blindState.side === 'REF');
  }
  const briefEl = document.getElementById('blind-brief');
  if (briefEl) {
    const brief = getBlindBrief(blindState.groupKey);
    briefEl.innerHTML =
      '<strong>What to listen for:</strong> ' +
      brief.task +
      '<span class="sub">' +
      brief.listen +
      ' Rate negative if Take A is cleaner/more musical, positive if Take B is better, or 0 if indistinguishable.</span>';
  }
  document.getElementById('blind-reveal-btn').textContent =
    blindState.revealed ? 'Hide This Group' : 'Reveal This Group';

  if (!pair) {
    document.getElementById('blind-pair-title').textContent = 'No comparable pairs in this group';
    return;
  }
  document.getElementById('blind-pair-title').textContent = blindState.revealed
    ? (pair.isNull ? '[NULL CONTROL] ' : '') + 'Take A: ' + pair.a.label + '   vs   Take B: ' + pair.b.label
    : blindState.groupKey + ' -- Blind Pair #' + (blindState.idx + 1) + ' (Take A vs Take B)';
  document.getElementById('blind-status').textContent = blindState.revealed
    ? pair.isNull
      ? 'Revealed: Identical Null Control (A == B)'
      : 'Labels revealed'
    : 'Labels hidden (includes hidden identical controls)';

  const slider = document.getElementById('blind-slider');
  if (slider) slider.value = pair.score === null ? 0 : Math.round(pair.score * 10);
  const readout = document.getElementById('blind-scale-readout');
  if (readout) readout.textContent = describeRating(pair.score);
  document.querySelectorAll('#blind-ticks .blind-tick').forEach((btn) => {
    const v = Number(btn.dataset.val);
    btn.classList.toggle('active', pair.score !== null && Math.abs(pair.score - v) < 0.05);
  });

  const card = document.getElementById('blind-scorecard');
  if (!blindState.revealed) {
    card.innerHTML = '';
    return;
  }

  // Calibrate perceptual noise floor from rated hidden null-control pairs (A == B).
  const ratedNulls = blindState.pairs.filter((p) => p.isNull && p.score !== null);
  const nullMax = ratedNulls.length
    ? Math.max(...ratedNulls.map((p) => Math.abs(p.score)))
    : 0;
  const nullRms = ratedNulls.length
    ? Math.sqrt(ratedNulls.reduce((s, p) => s + p.score * p.score, 0) / ratedNulls.length)
    : 0;
  // Minimum perceptual threshold: max of observed null error or 0.35 CMOS.
  const noiseFloor = ratedNulls.length ? Math.max(0.35, nullMax) : 0.5;

  // Aggregate per-engine signed CMOS margin across all rated non-null pairs.
  // Positive score favors B (so B gets +score, A gets -score).
  const stats = new Map();
  const addStat = (label, delta, aboveFloor) => {
    if (!stats.has(label)) stats.set(label, { sum: 0, n: 0, clearWins: 0, clearLosses: 0 });
    const s = stats.get(label);
    s.sum += delta;
    s.n += 1;
    if (aboveFloor && delta > 0) s.clearWins += 1;
    if (aboveFloor && delta < 0) s.clearLosses += 1;
  };

  const rows = blindState.pairs
    .map((p, i) => {
      if (p.score === null) {
        const tag = p.isNull ? '<span class="badge info">NULL CONTROL</span>' : '<span class="pill">Unrated</span>';
        return '<tr><td>#' + (i + 1) + '</td><td>' + p.a.label + '</td><td>' + p.b.label + '</td><td>--</td><td>' + tag + '</td></tr>';
      }
      const absS = Math.abs(p.score);
      const sign = p.score > 0 ? '+' : '';
      const scoreTxt = sign + p.score.toFixed(1);
      if (p.isNull) {
        const cls = absS <= 0.35 ? 'pass' : absS <= 1.0 ? 'warn' : 'fail';
        const note = absS <= 0.35
          ? 'Calibrated (detected identical)'
          : 'False positive drift (' + scoreTxt + ' on identical pair)';
        return '<tr><td>#' + (i + 1) + '</td><td>' + p.a.label + '</td><td>' + p.b.label + '</td><td><strong>' + scoreTxt + '</strong></td><td><span class="badge ' + cls + '">NULL CONTROL</span> ' + note + '</td></tr>';
      }
      const aboveFloor = absS > noiseFloor;
      addStat(p.a.label, -p.score, aboveFloor);
      addStat(p.b.label, +p.score, aboveFloor);
      let verdict;
      if (!aboveFloor) {
        verdict = '<span class="badge info">WITHIN NOISE FLOOR (&lt;=' + noiseFloor.toFixed(1) + ')</span> Practically indistinguishable';
      } else {
        const winner = p.score < 0 ? p.a.label : p.b.label;
        verdict = '<span class="badge pass">CLEAR DIFF</span> +' + absS.toFixed(1) + ' -> <strong>' + winner + '</strong>';
      }
      return '<tr><td>#' + (i + 1) + '</td><td>' + p.a.label + '</td><td>' + p.b.label + '</td><td><strong>' + scoreTxt + '</strong></td><td>' + verdict + '</td></tr>';
    })
    .join('');

  const calHtml =
    '<div class="blind-cal">' +
    '<span><strong>Listener Calibration (Hidden Null Controls):</strong> ' +
    (ratedNulls.length
      ? ratedNulls.length + ' rated | Max |err|: <strong>' + nullMax.toFixed(1) + '</strong> | RMS: <strong>' + nullRms.toFixed(2) + '</strong> | Active Noise Floor: <strong>+/-' + noiseFloor.toFixed(1) + '</strong>'
      : 'No hidden null-control pairs rated yet (default noise floor: +/-0.5). Rate more pairs to calibrate.') +
    '</span></div>';

  const summaryRows = [...stats.entries()]
    .map(([lbl, s]) => ({ lbl, mean: s.sum / s.n, n: s.n, clearWins: s.clearWins, clearLosses: s.clearLosses }))
    .sort((x, y) => y.mean - x.mean)
    .map((x) => {
      const sign = x.mean > 0 ? '+' : '';
      const cls = x.mean > noiseFloor * 0.5 ? 'pass' : x.mean < -noiseFloor * 0.5 ? 'fail' : 'info';
      return '<tr><td><strong>' + x.lbl + '</strong></td><td><span class="badge ' + cls + '">' + sign + x.mean.toFixed(2) + ' CMOS</span></td><td>' + x.clearWins + 'W / ' + x.clearLosses + 'L (above +/-' + noiseFloor.toFixed(1) + ' floor)</td><td>' + x.n + ' comparisons</td></tr>';
    })
    .join('');

  const engineTable = summaryRows
    ? '<div class="table-wrap" style="margin-bottom:12px"><table><thead><tr><th>Engine</th><th>Mean Signed Margin (CMOS)</th><th>Above-Floor Record</th><th>Sample Size</th></tr></thead><tbody>' +
      summaryRows +
      '</tbody></table></div>'
    : '';

  card.innerHTML =
    calHtml +
    engineTable +
    '<div class="table-wrap"><table><thead><tr><th>Pair</th><th>Take A</th><th>Take B</th><th>Rating (-A / +B)</th><th>Calibration &amp; Verdict</th></tr></thead><tbody>' +
    rows +
    '</tbody></table></div>';
}

document.addEventListener('keydown', (e) => {
  if (e.target && ['INPUT', 'SELECT', 'TEXTAREA'].includes(e.target.tagName)) return;
  if (!blindState.active) return;
  if (e.key === 'a' || e.key === 'A') {
    blindSwitchSide('A');
  } else if (e.key === 'b' || e.key === 'B') {
    blindSwitchSide('B');
  } else if (e.key === 'r' || e.key === 'R') {
    blindSwitchSide('REF');
  } else if (e.key === ' ') {
    e.preventDefault();
    blindTogglePlay();
  }
});

buildBlindGroups();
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
