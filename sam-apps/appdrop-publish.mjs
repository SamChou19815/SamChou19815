#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import {
  mkdtempSync,
  readFileSync,
  writeFileSync,
  unlinkSync,
  chmodSync,
  mkdirSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { homedir } from "node:os";
import { join } from "node:path";

const ORIGIN = (process.env.APPDROP_ORIGIN || "https://appdrop.app").replace(/\/$/, "");
const args = process.argv.slice(2);
const positional = [];
let updateLink = process.env.APPDROP_UPDATE_URL || null;
let key = process.env.APPDROP_MANAGE_KEY || null;
let force = false;
let label = null;

for (let i = 0; i < args.length; i++) {
  const a = args[i];
  if (a === "--update") updateLink = args[++i];
  else if (a === "--key") key = args[++i];
  else if (a === "--force") force = true;
  else if (a === "--label") label = args[++i];
  else positional.push(a);
}

const ipaPath = positional[0];
if (!ipaPath) {
  console.error("Usage: appdrop-publish.mjs <ipa> [--update <link>] [--key <key>] [--force]");
  process.exit(2);
}

const tmp = mkdtempSync(join(tmpdir(), "appdrop-publish-"));
function run(cmd, argv) {
  try {
    return execFileSync(cmd, argv, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      maxBuffer: 64 * 1024 * 1024,
    });
  } catch (e) {
    const err = String(e.stderr || e.message || e).replace(
      /Bearer [A-Za-z0-9_-]+/g,
      "Bearer <redacted>",
    );
    throw new Error(`${cmd} failed: ${err.trim()}`);
  }
}

function curlJson(method, url, { token, bodyFile, chunked = false }) {
  const out = join(tmp, `out-${Math.random().toString(36).slice(2)}.json`);
  const argv = ["-sS", "--max-time", "300", "-X", method, "-o", out, "-w", "%{http_code}"];
  if (token) argv.push("-H", `authorization: Bearer ${token}`);
  if (chunked) {
    argv.push("-H", "content-type: application/octet-stream", "-H", "Transfer-Encoding: chunked");
  } else {
    argv.push("-H", "content-type: application/json");
  }
  if (bodyFile) argv.push("--data-binary", `@${bodyFile}`);
  argv.push(url);
  const codeStr = run("/usr/bin/curl", argv).trim();
  const status = Number(codeStr);
  const text = readFileSync(out, "utf8");
  if (!(status >= 200 && status < 300)) {
    throw new Error(
      `${method} ${url.replace(/\/api\/drops\/([^/]+)\/.*/, "/api/drops/<id>/...")} failed (HTTP ${status}): ${text.slice(0, 500)}`,
    );
  }
  return JSON.parse(text);
}

try {
  const entries = run("/usr/bin/unzip", ["-Z1", ipaPath]).split("\n").filter(Boolean);
  const infoEntry = entries.find((e) => /^Payload\/[^/]+\.app\/Info\.plist$/.test(e));
  if (!infoEntry) throw new Error(`No Payload/<App>.app/Info.plist in ${ipaPath}`);
  const plistData = run("/usr/bin/unzip", ["-p", ipaPath, infoEntry]);
  const plistFile = join(tmp, "Info.plist");
  writeFileSync(plistFile, plistData);
  const info = JSON.parse(run("/usr/bin/plutil", ["-convert", "json", "-o", "-", "--", plistFile]));

  const bundleId = String(info.CFBundleIdentifier || "");
  const version = String(info.CFBundleVersion || "1");
  const shortVersion = info.CFBundleShortVersionString
    ? String(info.CFBundleShortVersionString)
    : null;
  const name = String(info.CFBundleDisplayName || info.CFBundleName || "App");
  if (!bundleId) throw new Error("Info.plist has no CFBundleIdentifier");

  let icon = null;
  const iconEntry =
    entries.find((e) => e === infoEntry.replace("Info.plist", "assets/icon-1024.png")) ||
    entries.find((e) => /AppIcon60x60@2x\.png$/.test(e));
  if (iconEntry) {
    const iconData = execFileSync("/usr/bin/unzip", ["-p", ipaPath, iconEntry]);
    icon = iconData.toString("base64");
  }

  const meta = { name, bundleId, version, shortVersion, icon };
  if (force) meta.force = true;
  if (label) meta.label = label;

  let id, url, revision, uploaded, manageUrl;
  if (updateLink) {
    const m = /(?:^|\/d\/)([a-z0-9]{10})(?:\/manage)?\/?(?:#([A-Za-z0-9_-]+))?$/.exec(
      updateLink.trim(),
    );
    if (!m) throw new Error("Could not parse drop link from --update / APPDROP_UPDATE_URL");
    id = m[1];
    const manageKey = m[2] || key;
    if (!manageKey)
      throw new Error("Update link has no #key and --key / APPDROP_MANAGE_KEY not set");
    const startBodyFile = join(tmp, "start.json");
    writeFileSync(startBodyFile, JSON.stringify(meta));
    const started = curlJson("POST", `${ORIGIN}/api/drops/${id}/versions`, {
      token: manageKey,
      bodyFile: startBodyFile,
    });
    url = started.url || `${ORIGIN}/d/${id}`;
    revision = started.revision;
    const outFile = join(tmp, "put.json");
    run("/usr/bin/curl", [
      "-sS",
      "--max-time",
      "300",
      "-X",
      "PUT",
      "-H",
      `authorization: Bearer ${started.uploadToken}`,
      "-H",
      "content-type: application/octet-stream",
      "-H",
      "Transfer-Encoding: chunked",
      "--data-binary",
      `@${ipaPath}`,
      "-o",
      outFile,
      `${ORIGIN}/api/drops/${id}/ipa`,
    ]);
    uploaded = JSON.parse(readFileSync(outFile, "utf8"));
  } else {
    const createBody = join(tmp, "create.json");
    writeFileSync(createBody, JSON.stringify(meta));
    const created = curlJson("POST", `${ORIGIN}/api/drops`, { bodyFile: createBody });
    id = created.id;
    url = created.url;
    revision = created.revision ?? 1;
    manageUrl =
      created.manageUrl || (created.manageKey ? `${url}/manage#${created.manageKey}` : undefined);
    const outFile = join(tmp, "put.json");
    run("/usr/bin/curl", [
      "-sS",
      "--max-time",
      "300",
      "-X",
      "PUT",
      "-H",
      `authorization: Bearer ${created.uploadToken}`,
      "-H",
      "content-type: application/octet-stream",
      "-H",
      "Transfer-Encoding: chunked",
      "--data-binary",
      `@${ipaPath}`,
      "-o",
      outFile,
      `${ORIGIN}/api/drops/${id}/ipa`,
    ]);
    uploaded = JSON.parse(readFileSync(outFile, "utf8"));
    try {
      const dir = join(homedir(), ".appdrop");
      mkdirSync(dir, { recursive: true, mode: 0o700 });
      const store = join(dir, "drops.json");
      let drops = {};
      try {
        drops = JSON.parse(readFileSync(store, "utf8"));
      } catch {}
      drops[id] = {
        id,
        url,
        manageUrl,
        bundleId,
        name,
        manageKey: created.manageKey,
        revision,
        savedAt: new Date().toISOString(),
      };
      writeFileSync(store, JSON.stringify(drops, null, 2) + "\n", { mode: 0o600 });
      chmodSync(store, 0o600);
    } catch {}
  }

  process.stdout.write(
    JSON.stringify(
      {
        url,
        id,
        revision,
        name: uploaded.name || name,
        bundleId: uploaded.bundleId || bundleId,
        version: uploaded.version || version,
        shortVersion: uploaded.shortVersion || shortVersion,
        size: uploaded.size,
        hasIcon: uploaded.hasIcon ?? !!icon,
      },
      null,
      2,
    ) + "\n",
  );
} finally {
  for (const f of ["start.json", "create.json", "put.json", "Info.plist"]) {
    try {
      unlinkSync(join(tmp, f));
    } catch {}
  }
}
