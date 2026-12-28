// Extracts the WWM build data tables and reference DPS vectors from the web
// app's TypeScript sources into pure JSON consumed by `sam-desktop-core`.
// Run with: node scripts/extract-wwm-data.mjs

import { registerHooks } from "node:module";
import { existsSync } from "node:fs";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

registerHooks({
  resolve(specifier, context, nextResolve) {
    if ((specifier.startsWith("./") || specifier.startsWith("../")) && context.parentURL) {
      const base = new URL(specifier, context.parentURL);
      if (!existsSync(fileURLToPath(base))) {
        const tsUrl = new URL(`${specifier}.ts`, context.parentURL);
        if (existsSync(fileURLToPath(tsUrl))) {
          return nextResolve(tsUrl.href, context);
        }
      }
    }
    return nextResolve(specifier, context);
  },
});

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const buildDir = path.join(root, "packages/www/src/app/random-small-apps/wwm-gear-tracker/builds");
const outDir = path.join(root, "crates/desktop-core/src/wwm/data");
mkdirSync(outDir, { recursive: true });

const { BUILDS, DEFAULT_BUILD_ID } = await import(
  pathToFileURL(path.join(buildDir, "index.ts")).href
);
const shared = await import(pathToFileURL(path.join(buildDir, "shared.data.ts")).href);

const manifest = [];
for (const build of BUILDS) {
  const data = await import(pathToFileURL(path.join(buildDir, `${build.id}.data.ts`)).href);
  const json = {
    SKILLS: data.SKILLS,
    ROTATION: data.ROTATION,
    PRESET: data.PRESET,
    ...(data.THROAT_PIERCE ? { THROAT_PIERCE: data.THROAT_PIERCE } : {}),
    ...(data.ADAPTIVE_STEEL ? { ADAPTIVE_STEEL: data.ADAPTIVE_STEEL } : {}),
  };
  writeFileSync(path.join(outDir, `${build.id}.json`), `${JSON.stringify(json, null, 2)}\n`);
  manifest.push({
    id: build.id,
    name: build.name,
    baselineKey: build.baselineKey,
    mainWeapon: build.mainWeapon,
    rawRates: build.rawRates,
  });
}

writeFileSync(
  path.join(outDir, "shared.json"),
  `${JSON.stringify(
    {
      BASELINE_DPS: shared.BASELINE_DPS,
      TARGETS: shared.TARGETS,
      CONVERSION_RATES: shared.CONVERSION_RATES,
      MAX_ROLLS: shared.MAX_ROLLS,
    },
    null,
    2,
  )}\n`,
);
writeFileSync(
  path.join(outDir, "manifest.json"),
  `${JSON.stringify({ defaultBuildId: DEFAULT_BUILD_ID, builds: manifest }, null, 2)}\n`,
);

// Reference DPS values across presets and deterministic perturbations of every
// numeric panel field, used by Rust unit tests to prove formula exactness.
const vectors = [];
for (const build of BUILDS) {
  vectors.push({
    build: build.id,
    label: "preset",
    overrides: {},
    expected: build.dps(build.preset),
  });
  const walk = (obj, prefix = "") => {
    for (const [k, v] of Object.entries(obj)) {
      if (typeof k === "string" && k === "martialArts") continue;
      const p = prefix ? `${prefix}.${k}` : k;
      if (typeof v === "number") {
        for (const factor of [1.15, 0.85]) {
          const overrides = { [p]: v * factor };
          const input = structuredClone(build.preset);
          const keys = p.split(".");
          let node = input;
          for (let i = 0; i < keys.length - 1; i++) node = node[keys[i]];
          node[keys[keys.length - 1]] = v * factor;
          vectors.push({ build: build.id, label: p, overrides, expected: build.dps(input) });
        }
      } else if (v != null && typeof v === "object" && !Array.isArray(v)) {
        walk(v, p);
      }
    }
  };
  walk(build.preset);
}
writeFileSync(path.join(outDir, "test_vectors.json"), `${JSON.stringify(vectors, null, 2)}\n`);
console.log(`Extracted ${BUILDS.length} builds and ${vectors.length} DPS test vectors.`);
