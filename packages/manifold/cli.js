#!/usr/bin/env node
// @ts-self-types="./cli.d.ts"
import { parseArgs } from './cli/args.js';
import { cmdBuild } from './cli/blood.js';
import { cmdBundleUi } from './cli/bundle-ui.js';
import { cmdDescribe, cmdPacks } from './cli/describe.js';
import { cmdGuide } from './cli/guide.js';
import { cmdHub } from './cli/hub.js';
import { cmdInit } from './cli/init.js';
import { cmdInspect, cmdRender } from './cli/inspect-render.js';
import { cmdLint } from './cli/lint.js';
import { cmdMcp } from './cli/mcp.js';
import { cmdExport, cmdPackage } from './cli/package-export.js';
import { cmdPreview } from './cli/preview.js';
import { PKG_META } from './cli/shared.js';
import { cmdUpgrade } from './cli/upgrade.js';
import { cmdVerify } from './cli/verify.js';

const PKG_VERSION = PKG_META.version;

const HELP = `manifold — inspect, render, preview, package, export, and scaffold Manifold audio devices

Usage:
  manifold guide    [topic] [--json]
  manifold describe [primitive | list] [--json]
  manifold packs    [core | <pack-id>] [--json]
  manifold inspect  <device.js|.ts|index.html|dir> [--ui] [--ui-svg <out.svg>] [--propose-layouts]
                    [--viewport 1280x800] [--confined] [--json]
  manifold lint     <device.js|.ts> [--strict] [--confined] [--json]
  manifold render   <device.js|.ts> [--confined] [--input chord|saw|sine|noise|impulse|silence|<in.wav>]
                    [--seconds 1.5] [--rate 48000] [--note 60,64,67 | --score cues.json] [--preset <name>]
                    [--set key=val,...] [--compare key=a:b] [--analyze pitches]
                    [--module <node.wasm>] [--out out.wav] [--json]
  manifold verify   <device.js|.ts> [--seed 1337] [--trials 8] [--replay v1:<seed>:<trial>]
                    [--budget-pct 80] [--rate 48000] [--seconds 1.6] [--allow-silent] [--json]
  manifold preview  <device.js | dir> [--port 0] [--isolated]
  manifold hub      [--port 4780] [--bind 0.0.0.0] [--deck-dir <path>] [--no-mdns] [--json]
  manifold package  <device.js> [--out <dir>] [--id <reverse.dns>] [--name <Name>]
                    [--vendor <Vendor>] [--plugin-version 0.1.0] [--category Fx|Instrument] [--json]
  manifold export   <device.js | export.json> [--out <dir>] [--format clap,vst3,auv2,auv3]
                    [--prebuilt] [--shell-dir <dir>] [--compile] [--standalone]
                    [--editor auto|native|webview] [--repo <manifold-checkout>]
                    [--target <triple>] [--no-web-build] [--json]
  manifold init     <dir> [--effect | --instrument | --rack | --blood] [--web]
  manifold build    [dir] [--wasm | --native | --all] [--opt 3|z] [--no-test] [--out <dir>] [--json]
  manifold bundle-ui <entry.js> [--out <file>] [--device <device.js>] [--css <styles.css>]
                    [--role instrument|effect] [--width 1440] [--height 900] [--prefix <NAME>] [--json]
  manifold mcp      [list | proxy] [--instance <id-or-name>] [--json]
  manifold upgrade  [--check] [--force] [--nightly] [--version <semver>] [--json]

Run 'manifold <command> --help' for command options.`;

async function main() {
  const [command, ...rest] = process.argv.slice(2);
  if (!command || command === '--help' || command === '-h' || command === 'help') {
    console.log(HELP);
    return 0;
  }
  if (command === '--version' || command === '-v' || command === '-V' || command === 'version') {
    console.log(`manifold ${PKG_VERSION}`);
    return 0;
  }
  const { positionals, flags } = parseArgs(rest);
  switch (command) {
    case 'guide':
      return cmdGuide(positionals, flags);
    case 'describe':
      return cmdDescribe(positionals, flags);
    case 'packs':
      return await cmdPacks(positionals, flags);
    case 'inspect':
      return await cmdInspect(positionals, flags);
    case 'lint':
      return await cmdLint(positionals, flags);
    case 'render':
      return await cmdRender(positionals, flags);
    case 'verify':
      return await cmdVerify(positionals, flags);
    case 'preview':
      return await cmdPreview(positionals, flags);
    case 'hub':
      return await cmdHub(positionals, flags);
    case 'package':
      return await cmdPackage(positionals, flags);
    case 'export':
      return await cmdExport(positionals, flags);
    case 'init':
      return await cmdInit(positionals, flags);
    case 'build':
      return await cmdBuild(positionals, flags);
    case 'bundle-ui':
      return await cmdBundleUi(positionals, flags);
    case 'mcp':
      return await cmdMcp(positionals, flags);
    case 'upgrade':
    case 'update':
      return await cmdUpgrade(positionals, flags);
    default:
      console.error(`Unknown manifold command: ${command}\n\n${HELP}`);
      return 2;
  }
}

main()
  .then((code) => {
    process.exitCode = code ?? 0;
  })
  .catch((err) => {
    const message = err?.message ?? String(err);
    if (process.argv.includes('--json')) {
      const suggestions = err?.details?.suggestions;
      const errorObj = {
        code: err?.code ?? err?.name ?? 'error',
        message,
        ...(Array.isArray(suggestions) && suggestions.length ? { suggestions } : {}),
        ...(err?.details && Object.keys(err.details).length ? { details: err.details } : {}),
      };
      console.log(JSON.stringify({ ok: false, valid: false, error: errorObj }, null, 2));
    } else {
      console.error(message);
    }
    process.exitCode = 2;
  });
