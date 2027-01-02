import { mkdirSync, writeFileSync } from "node:fs";
import {
  audio,
  createDevice,
  foaEncoder,
  foaMixer,
  foaDecoder,
} from "./base/packages/manifold/index.js";
import {
  createPluginExportManifest,
  createDevicePackage,
} from "./base/packages/manifold/package.js";
for (const mode of ["wire", "named", "pairs"]) {
  const name = "W04-" + mode;
  const id = "arts.shamanic.manifold." + name;
  const d = createDevice({ id: "w04-" + mode, name });
  const source = d.input("source", audio.channels(mode === "wire" ? 6 : 5), {
    name: "Source",
  });
  if (mode === "wire") {
    const out = d.output("discrete", audio.channels(6), { name: "Discrete" });
    for (let i = 0; i < 6; i++) d.connect(source.select(i), out.select(i));
  } else {
    let field;
    for (const [i, azimuth] of [30, -30, 0, 110, -110].entries()) {
      const encoder = d.add("speaker" + i, foaEncoder, {
        azimuth,
        rolloff: 0,
        doppler: 0,
        airAbsorption: 0,
        spread: 0,
      });
      d.connect(source.select(i, i), encoder.inputs.audio);
      if (field) {
        const sum = d.add("sum" + i, foaMixer, {
          gainA: 1,
          gainB: 1,
          master: 1,
        });
        d.connect(field, sum.inputs.a);
        d.connect(encoder.outputs.foa, sum.inputs.b);
        field = sum.outputs.foa;
      } else field = encoder.outputs.foa;
    }
    const dec = d.add("decoder", foaDecoder, {
      layout: "Surround51",
      maxRe: 0,
      width: 1,
    });
    d.connect(field, dec.inputs.foa);
    for (const [pair, from, left, right] of [
      ["front", "audio", "L", "R"],
      ["center", "centerLfe", "C", "LFE"],
      ["surround", "rear", "Ls", "Rs"],
    ]) {
      if (mode === "pairs") {
        const out = d.output(pair, audio.stereo, {
          name: left + " / " + right,
        });
        d.connect(dec.outputs[from], out);
      } else {
        for (const [ch, label] of [left, right].entries()) {
          const out = d.output("bus" + label, audio.mono, { name: label });
          d.connect(dec.outputs[from].select(ch), out);
        }
      }
    }
  }
  if (!d.validate().valid) throw Error(JSON.stringify(d.validate()));
  const pkg = await createDevicePackage(d, { packageId: id });
  const manifest = createPluginExportManifest({ name, id });
  mkdirSync(mode, { recursive: true });
  writeFileSync(mode + "/project.package.json", JSON.stringify(pkg));
  writeFileSync(mode + "/export.json", JSON.stringify(manifest));
  console.log(name, JSON.stringify(pkg.state.signal.io).slice(0, 630));
}
