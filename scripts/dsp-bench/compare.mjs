#!/usr/bin/env node
// Compare two DSP bench metrics.json runs (baseline vs candidate) across all 6
// acoustic families, printing a crisp CLI diff table (quality + SIMD CPU RT%)
// and optionally emitting a standalone dark HTML diff report (zero emoji, zero CDN).
//
// Usage:
//   node scripts/dsp-bench/compare.mjs <baseline.json> <candidate.json> [--out diff.html]

import fs from 'node:fs';
import path from 'node:path';

const GRADE_RANK = { FAIL: 0, WARN: 1, INFO: 2, PASS: 3 };

function esc(s) {
  return String(s ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function isNum(v) {
  return typeof v === 'number' && Number.isFinite(v);
}

function fmtVal(v, suffix = '', digits = 2) {
  if (!isNum(v)) return '--';
  return `${v.toFixed(digits)}${suffix}`;
}

function fmtDelta(a, b, suffix = '', lowerIsBetter = true, digits = 2, eps = 0.05) {
  if (!isNum(a) || !isNum(b)) return { text: '--', cls: 'flat', regressed: false };
  const d = b - a;
  const sign = d > 0 ? '+' : '';
  const text = `${sign}${d.toFixed(digits)}${suffix}`;
  if (Math.abs(d) < eps) return { text, cls: 'flat', regressed: false };
  const improved = lowerIsBetter ? d < 0 : d > 0;
  return { text, cls: improved ? 'better' : 'worse', regressed: !improved };
}

function fmtCpuDelta(a, b) {
  if (!isNum(a) || !isNum(b) || a <= 0) return { text: '--', cls: 'flat' };
  const pct = ((b - a) / a) * 100;
  const speedup = a / Math.max(b, 0.001);
  const sign = pct > 0 ? '+' : '';
  const cls = pct <= -5 ? 'better' : pct >= 10 ? 'worse' : 'flat';
  const ratio = speedup >= 1.05 ? ` (${speedup.toFixed(2)}x)` : '';
  return { text: `${sign}${pct.toFixed(1)}%${ratio}`, cls };
}

function indexByKey(arr) {
  const map = new Map();
  for (const item of arr || []) {
    map.set(item.key || item.label || String(item.target_Hz), item);
  }
  return map;
}

function collectFamilyDiffs(base, cand) {
  const bf = base.families || {};
  const cf = cand.families || {};
  const specs = [
    {
      id: 'nonlinear',
      title: '1. Nonlinear / Saturation',
      baseRows: bf.nonlinear?.results || [],
      candRows: cf.nonlinear?.results || [],
      metrics: [
        { key: 'mean_aliasing_dBc', label: 'Mean Alias', suffix: ' dBc', lower: true, eps: 0.5 },
        { key: 'worst_aliasing_dBc', label: 'Peak Alias', suffix: ' dBc', lower: true, eps: 0.5 },
        { key: 'smpte_imd_dB', label: 'SMPTE IMD', suffix: ' dB', lower: true, eps: 0.5 },
      ],
    },
    {
      id: 'reverb',
      title: '2. Reverbs & Spaces',
      baseRows: bf.reverb?.results || [],
      candRows: cf.reverb?.results || [],
      metrics: [
        { key: 'echo_density_late', label: 'Late eta', suffix: '', lower: false, eps: 0.02 },
        { key: 'mixing_time_ms', label: 't_mix', suffix: ' ms', lower: true, eps: 5.0 },
        {
          key: 'tail_modal_peak_to_med_dB',
          label: 'Modal Pk',
          suffix: ' dB',
          lower: true,
          eps: 0.5,
        },
      ],
    },
    {
      id: 'filters',
      title: '3. Analog Filters (1x / 4x OS)',
      baseRows: bf.filters?.analog || [],
      candRows: cf.filters?.analog || [],
      metrics: [
        { key: 'fc14k_err_pct', label: 'fc14k Err', suffix: '%', absLower: true, eps: 0.5 },
        {
          key: 'res10k_tuning_err_cents',
          label: 'Res10k Err',
          suffix: ' ct',
          absLower: true,
          eps: 3.0,
        },
      ],
    },
    {
      id: 'dynamics',
      title: '4. Dynamics',
      baseRows: bf.dynamics?.results || [],
      candRows: cf.dynamics?.results || [],
      metrics: [
        {
          key: 'isp_zone_true_peak_dBTP',
          label: 'ISP True Pk',
          suffix: ' dBTP',
          lower: true,
          eps: 0.1,
        },
        {
          key: 'attack_overshoot_dB',
          label: 'Atk Overshoot',
          suffix: ' dB',
          lower: true,
          eps: 0.3,
        },
      ],
    },
    {
      id: 'spectral',
      title: '5. Pitch / Time / Spectral',
      baseRows: bf.spectral?.pitch_processors || [],
      candRows: cf.spectral?.pitch_processors || [],
      metrics: [
        { key: 'neutral_zimtohrli_mos', label: '0st MOS', suffix: '', lower: false, eps: 0.05 },
        { key: 'poly_hnr_up7_dB', label: '+7st HNR', suffix: ' dB', lower: false, eps: 0.4 },
        {
          key: 'formant_env_dist_up7_dB',
          label: '+7st Formant',
          suffix: ' dB',
          lower: true,
          eps: 0.3,
        },
      ],
    },
    {
      id: 'synths',
      title: '6. Synths & Physical Models',
      baseRows: bf.synths?.results || [],
      candRows: cf.synths?.results || [],
      metrics: [
        {
          key: 'max_abs_intonation_cents',
          label: 'Max Intonation',
          suffix: ' ct',
          lower: true,
          eps: 0.5,
        },
        {
          key: 'worst_high_note_alias_dBc',
          label: 'Worst Alias',
          suffix: ' dBc',
          lower: true,
          eps: 0.5,
        },
      ],
    },
  ];

  const out = [];
  const summary = {
    improvedGrades: 0,
    regressedGrades: 0,
    addedCases: 0,
    cpuBaseSum: 0,
    cpuCandSum: 0,
    cpuPaired: 0,
  };

  for (const spec of specs) {
    const bMap = indexByKey(spec.baseRows);
    const cMap = indexByKey(spec.candRows);
    const keys = [...new Set([...bMap.keys(), ...cMap.keys()])];
    const rows = [];

    for (const key of keys) {
      const b = bMap.get(key) || null;
      const c = cMap.get(key) || null;
      if (!b && c) summary.addedCases++;
      const label =
        c?.label ||
        b?.label ||
        (c ? `${c.topology} (${c.oversample}x OS)` : `${b.topology} (${b.oversample}x OS)`);
      const bGrade = b?.grade || 'NEW';
      const cGrade = c?.grade || 'REMOVED';
      let gradeCls = 'flat';
      if (b && c && bGrade !== cGrade) {
        if ((GRADE_RANK[cGrade] ?? 0) > (GRADE_RANK[bGrade] ?? 0)) {
          gradeCls = 'better';
          summary.improvedGrades++;
        } else {
          gradeCls = 'worse';
          summary.regressedGrades++;
        }
      } else if (!b && c) {
        gradeCls = 'info';
      }

      const cells = spec.metrics.map((m) => {
        const bv = b?.[m.key];
        const cv = c?.[m.key];
        let delta;
        if (m.absLower && isNum(bv) && isNum(cv)) {
          const dAbs = Math.abs(cv) - Math.abs(bv);
          const sign = dAbs > 0 ? '+' : '';
          const cls = Math.abs(dAbs) < m.eps ? 'flat' : dAbs < 0 ? 'better' : 'worse';
          delta = { text: `${sign}${dAbs.toFixed(1)}${m.suffix} |err|`, cls };
        } else {
          delta = fmtDelta(bv, cv, m.suffix, m.lower, 2, m.eps);
        }
        return {
          label: m.label,
          base: fmtVal(bv, m.suffix),
          cand: fmtVal(cv, m.suffix),
          delta: delta.text,
          cls: delta.cls,
        };
      });

      const bCpu = b?.cpu_rt_pct;
      const cCpu = c?.cpu_rt_pct;
      if (isNum(bCpu) && isNum(cCpu) && !key.startsWith('ref_')) {
        summary.cpuBaseSum += bCpu;
        summary.cpuCandSum += cCpu;
        summary.cpuPaired++;
      }
      const cpuDelta = fmtCpuDelta(bCpu, cCpu);

      rows.push({
        key,
        label,
        bGrade,
        cGrade,
        gradeCls,
        cells,
        bCpu: fmtVal(bCpu, '%'),
        cCpu: fmtVal(cCpu, '%'),
        cpuDelta,
      });
    }

    out.push({ id: spec.id, title: spec.title, metrics: spec.metrics, rows });
  }

  return { families: out, summary };
}

function printCliReport(base, cand, diff) {
  const { summary, families } = diff;
  console.log(`\n=== Manifold DSP Bench Diff: v${base.version} -> v${cand.version} ===`);
  const cpuPct =
    summary.cpuBaseSum > 0
      ? (((summary.cpuCandSum - summary.cpuBaseSum) / summary.cpuBaseSum) * 100).toFixed(1)
      : '0.0';
  console.log(
    `Grades: +${summary.improvedGrades} improved, ${summary.regressedGrades} regressed, ${summary.addedCases} new cases | Paired Manifold CPU sum: ${summary.cpuBaseSum.toFixed(2)}% -> ${summary.cpuCandSum.toFixed(2)}% (${Number(cpuPct) > 0 ? '+' : ''}${cpuPct}%)\n`,
  );

  for (const fam of families) {
    console.log(`--- ${fam.title} ---`);
    for (const r of fam.rows) {
      const mStr = r.cells
        .map((c) => `${c.label}: ${c.base} -> ${c.cand} (${c.delta})`)
        .join(' | ');
      const gStr = r.bGrade === r.cGrade ? r.cGrade : `${r.bGrade}->${r.cGrade}`;
      console.log(
        `  [${gStr.padEnd(10)}] ${r.label.padEnd(44)} | ${mStr} | CPU ${r.bCpu} -> ${r.cCpu} ${r.cpuDelta.text}`,
      );
    }
    console.log('');
  }
}

function buildDiffHtml(base, cand, diff) {
  const { summary, families } = diff;
  const cpuPct =
    summary.cpuBaseSum > 0
      ? ((summary.cpuCandSum - summary.cpuBaseSum) / summary.cpuBaseSum) * 100
      : 0;
  const cpuSpeedup = summary.cpuCandSum > 0 ? summary.cpuBaseSum / summary.cpuCandSum : 1.0;

  const sections = families
    .map((fam) => {
      const headers = [
        'Primitive / Case',
        'Grade',
        ...fam.metrics.map((m) => m.label),
        'CPU RT (Base -> Cand)',
      ];
      const th = headers.map((h) => `<th>${esc(h)}</th>`).join('');
      const trs = fam.rows
        .map((r) => {
          const gradeHtml =
            r.bGrade === r.cGrade
              ? `<span class="badge ${r.cGrade.toLowerCase()}">${esc(r.cGrade)}</span>`
              : `<span class="badge ${r.gradeCls}">${esc(r.bGrade)} -&gt; ${esc(r.cGrade)}</span>`;
          const metricCells = r.cells
            .map(
              (c) =>
                `<td><span class="muted">${esc(c.base)}</span> -&gt; <strong>${esc(c.cand)}</strong> <span class="delta ${c.cls}">(${esc(c.delta)})</span></td>`,
            )
            .join('');
          return `<tr><td>${esc(r.label)}</td><td>${gradeHtml}</td>${metricCells}<td><span class="muted">${esc(r.bCpu)}</span> -&gt; <strong>${esc(r.cCpu)}</strong> <span class="delta ${r.cpuDelta.cls}">${esc(r.cpuDelta.text)}</span></td></tr>`;
        })
        .join('\n');
      return `<section class="card"><h2>${esc(fam.title)}</h2><div class="table-wrap"><table><thead><tr>${th}</tr></thead><tbody>${trs}</tbody></table></div></section>`;
    })
    .join('\n');

  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Manifold DSP Diff: v${esc(base.version)} vs v${esc(cand.version)}</title>
<style>
  :root { --bg:#0b0e13; --surface:#131821; --surface2:#19202c; --border:#263142; --text:#e2e8f0; --muted:#94a3b8; --cyan:#38bdf8; --green:#34d399; --amber:#f59e0b; --red:#fb7185; }
  * { box-sizing:border-box; }
  body { margin:0; background:var(--bg); color:var(--text); font-family:ui-sans-serif,system-ui,-apple-system,Segoe UI,Roboto,sans-serif; line-height:1.5; }
  header { position:sticky; top:0; z-index:10; background:rgba(11,14,19,0.95); border-bottom:1px solid var(--border); padding:12px 24px; display:flex; justify-content:space-between; align-items:center; flex-wrap:wrap; gap:12px; }
  header h1 { margin:0; font-size:1.1rem; }
  header a { color:var(--cyan); text-decoration:none; font-size:0.85rem; padding:4px 10px; border:1px solid var(--border); border-radius:4px; background:var(--surface); }
  main { max-width:1520px; margin:0 auto; padding:20px 24px 64px; }
  .kpis { display:grid; grid-template-columns:repeat(auto-fit,minmax(190px,1fr)); gap:12px; margin-bottom:20px; }
  .kpi { background:var(--surface); border:1px solid var(--border); border-radius:6px; padding:12px 14px; }
  .kpi .k { font-size:0.74rem; color:var(--muted); text-transform:uppercase; letter-spacing:0.05em; }
  .kpi .v { font-size:1.3rem; font-weight:700; margin-top:2px; }
  .card { background:var(--surface); border:1px solid var(--border); border-radius:8px; padding:18px; margin-bottom:20px; }
  .card h2 { margin:0 0 12px; font-size:1.08rem; color:var(--cyan); }
  .table-wrap { overflow-x:auto; }
  table { width:100%; border-collapse:collapse; font-size:0.82rem; }
  th, td { text-align:left; padding:7px 10px; border-bottom:1px solid var(--border); white-space:nowrap; }
  th { color:var(--muted); background:var(--surface2); }
  .muted { color:var(--muted); }
  .delta { font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:0.78rem; }
  .better { color:var(--green); font-weight:600; }
  .worse { color:var(--red); font-weight:600; }
  .flat { color:var(--muted); }
  .badge { display:inline-block; padding:2px 7px; border-radius:3px; font-size:0.72rem; font-weight:700; }
  .badge.pass, .badge.better { background:rgba(52,211,153,0.16); color:var(--green); border:1px solid rgba(52,211,153,0.4); }
  .badge.warn { background:rgba(245,158,11,0.16); color:var(--amber); border:1px solid rgba(245,158,11,0.4); }
  .badge.fail, .badge.worse { background:rgba(251,113,133,0.18); color:var(--red); border:1px solid rgba(251,113,133,0.45); }
  .badge.info { background:rgba(56,189,248,0.14); color:var(--cyan); border:1px solid rgba(56,189,248,0.35); }
</style>
</head>
<body>
<header>
  <h1>Manifold DSP Bench Diff: Baseline v${esc(base.version)} -&gt; Candidate v${esc(cand.version)}</h1>
  <a href="index.html">Back to Lab Report</a>
</header>
<main>
  <div class="kpis">
    <div class="kpi"><div class="k">Baseline</div><div class="v">v${esc(base.version)}</div></div>
    <div class="kpi"><div class="k">Candidate</div><div class="v">v${esc(cand.version)}</div></div>
    <div class="kpi"><div class="k">Grades Improved</div><div class="v better">+${summary.improvedGrades}</div></div>
    <div class="kpi"><div class="k">Grade Regressions</div><div class="v ${summary.regressedGrades > 0 ? 'worse' : 'better'}">${summary.regressedGrades}</div></div>
    <div class="kpi"><div class="k">New Bench Cases</div><div class="v">${summary.addedCases}</div></div>
    <div class="kpi"><div class="k">Paired Manifold CPU</div><div class="v ${cpuPct <= -3 ? 'better' : cpuPct >= 5 ? 'worse' : ''}">${summary.cpuBaseSum.toFixed(1)}% -&gt; ${summary.cpuCandSum.toFixed(1)}% (${cpuPct > 0 ? '+' : ''}${cpuPct.toFixed(1)}% / ${cpuSpeedup.toFixed(2)}x)</div></div>
  </div>
  ${sections}
</main>
</body>
</html>`;
}

export function compareRuns(basePath, candPath, outHtmlPath = null) {
  const base = JSON.parse(fs.readFileSync(basePath, 'utf8'));
  const cand = JSON.parse(fs.readFileSync(candPath, 'utf8'));
  const diff = collectFamilyDiffs(base, cand);
  printCliReport(base, cand, diff);
  if (outHtmlPath) {
    fs.mkdirSync(path.dirname(path.resolve(outHtmlPath)), { recursive: true });
    fs.writeFileSync(outHtmlPath, buildDiffHtml(base, cand, diff));
    console.log(`HTML diff report written to ${outHtmlPath}`);
  }
  return diff;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const args = process.argv.slice(2);
  let outPath = null;
  const positional = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--out' && args[i + 1]) {
      outPath = args[++i];
    } else {
      positional.push(args[i]);
    }
  }
  if (positional.length < 2) {
    console.error(
      'Usage: node scripts/dsp-bench/compare.mjs <baseline.json> <candidate.json> [--out diff.html]',
    );
    process.exit(2);
  }
  compareRuns(positional[0], positional[1], outPath);
}
