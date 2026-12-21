#!/usr/bin/env node
/**
 * Multi-channel Zero-Trust release orchestrator for `MyGiga` (`https://cdn.seaow.com/updates/mygiga/<channel>/latest.json`).
 *
 * Signing resolution priority:
 *   1. `seaowsign mygiga <binary>` when `seaowsign` is available in PATH (Zero-Trust `workspace` oracle)
 *   2. Pre-existing fresh `<binary>.sig` (or `<binary>.minisig`) with `sig.mtimeMs >= bin.mtimeMs` and non-zero size
 *   3. Local `minisign -S -s "$MYGIGA_MINISIGN_KEY"` (strictly out-of-tree key path only)
 *
 * Atomic publication order:
 *   1. `updates/mygiga/<channel>/<version>/mygiga-windows-x64.exe` (+ `.sig`)
 *   2. `updates/mygiga/<channel>/<version>/MyGiga_<version>_x64-setup.exe` and
 *      `updates/mygiga/<channel>/MyGiga_latest_x64-setup.exe` (+ `.sig`) if an installer exists
 *   3. `updates/mygiga/<channel>/latest.json` (merging existing platforms for same version unless `--replace-platforms`)
 *   4. Post-publish public CDN verification (`latest.json?verify=<ts>` + bit-for-bit SHA-256 & byte-length check)
 */

import { execFileSync, spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  ALLOWED_CHANNELS,
  DEFAULT_PUBLIC_ORIGIN,
  isPinnedMyGigaUrl,
  publishFileAtomicSsh,
  resolveRemoteTarget,
  validatePublicOrigin,
} from "./publish_updates_ssh.mjs";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
export const REPO_ROOT = path.resolve(__dirname, "..");

const SEMVER_RE = /^\d+\.\d+\.\d+$/;

export function sha256FileHex(filePath) {
  const hash = crypto.createHash("sha256");
  hash.update(fs.readFileSync(filePath));
  return hash.digest("hex");
}

export function sha256BufferHex(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

/**
 * Validates that a Minisign `.sig` text contains a non-empty `untrusted comment:` header,
 * an `RU...` (prehashed `ED`) or `RW...` (legacy `Ed`) Ed25519 signature block, and a
 * `trusted comment:` line, returning normalized ASCII text and Base64 encoding for `latest.json`.
 */
export function parseAndEncodeMinisignSig(rawSigText) {
  if (typeof rawSigText !== "string") {
    throw new Error("Minisign signature text is missing");
  }
  const lines = rawSigText
    .replace(/^\uFEFF/, "")
    .split(/\r?\n/)
    .map((l) => l.trimEnd())
    .filter((l) => l.trim().length > 0);

  const hasValidSigPrefix =
    lines.length >= 2 && (lines[1].startsWith("RU") || lines[1].startsWith("RW"));
  if (
    lines.length < 4 ||
    !lines[0].startsWith("untrusted comment:") ||
    !hasValidSigPrefix ||
    !lines[2].startsWith("trusted comment:")
  ) {
    throw new Error("Malformed Minisign .sig file (expected 4-line Minisign signature block)");
  }
  const normalized = `${lines.join("\n")}\n`;
  const base64 = Buffer.from(normalized, "utf8").toString("base64");
  return { normalized, base64 };
}

export function findExecutableInPath(cmdName, env = process.env) {
  const pathVar = env.PATH || env.Path || "";
  const dirs = pathVar.split(path.delimiter).filter(Boolean);
  const exts =
    process.platform === "win32"
      ? ["", ".exe", ".cmd", ".bat", ".ps1"]
      : [""];
  for (const dir of dirs) {
    for (const ext of exts) {
      const full = path.join(dir, `${cmdName}${ext}`);
      try {
        if (fs.statSync(full).isFile()) {
          return full;
        }
      } catch {
        // Ignore non-existent PATH entries.
      }
    }
  }
  return null;
}

export function assertOutOfTreeSecretKey(keyPath, repoRoot = REPO_ROOT) {
  const resolvedKey = path.resolve(keyPath);
  const resolvedRepo = path.resolve(repoRoot);
  const prefix = resolvedRepo.endsWith(path.sep) ? resolvedRepo : `${resolvedRepo}${path.sep}`;
  if (
    resolvedKey.toLowerCase() === resolvedRepo.toLowerCase() ||
    resolvedKey.toLowerCase().startsWith(prefix.toLowerCase())
  ) {
    throw new Error(`Refusing in-repository secret key path: ${resolvedKey}`);
  }
  return resolvedKey;
}

/**
 * Ensures `<artifactPath>.sig` exists, is newer than or equal to `<artifactPath>`, and parses cleanly.
 */
export function ensureArtifactSignature(artifactPath, options = {}) {
  const env = options.env ?? process.env;
  const repoRoot = options.repoRoot ?? REPO_ROOT;
  const execFn = options.execFn ?? ((bin, args) => execFileSync(bin, args, { stdio: "inherit" }));

  const binStat = fs.statSync(artifactPath);
  if (!binStat.isFile() || binStat.size <= 0) {
    throw new Error(`Artifact missing or empty: ${artifactPath}`);
  }

  const sigPath = `${artifactPath}.sig`;
  const minisigPath = `${artifactPath}.minisig`;

  const seaowSignBin = options.seaowSignBin !== undefined ? options.seaowSignBin : findExecutableInPath("seaowsign", env);
  if (seaowSignBin) {
    execFn(seaowSignBin, ["mygiga", artifactPath]);
    if (!fs.existsSync(sigPath) && fs.existsSync(minisigPath)) {
      fs.copyFileSync(minisigPath, sigPath);
    }
  } else {
    let reusablePath = null;
    for (const candidate of [sigPath, minisigPath]) {
      if (fs.existsSync(candidate)) {
        const st = fs.statSync(candidate);
        if (st.isFile() && st.size > 0 && st.mtimeMs >= binStat.mtimeMs) {
          reusablePath = candidate;
          break;
        }
      }
    }

    if (reusablePath) {
      if (reusablePath !== sigPath) {
        fs.copyFileSync(reusablePath, sigPath);
      }
    } else if (env.MYGIGA_MINISIGN_KEY && env.MYGIGA_MINISIGN_KEY.trim().length > 0) {
      const keyFile = assertOutOfTreeSecretKey(env.MYGIGA_MINISIGN_KEY.trim(), repoRoot);
      const minisignBin = findExecutableInPath("minisign", env) ?? "minisign";
      execFn(minisignBin, ["-S", "-s", keyFile, "-m", artifactPath, "-x", sigPath]);
    } else {
      throw new Error(
        `No valid fresh signature found for ${artifactPath} (mtime >= binary required), 'seaowsign' is not in PATH, and MYGIGA_MINISIGN_KEY is unset.`
      );
    }
  }

  const sigStat = fs.statSync(sigPath);
  if (!sigStat.isFile() || sigStat.size <= 0 || sigStat.mtimeMs < binStat.mtimeMs) {
    throw new Error(`Signature ${sigPath} is missing, empty, or older than ${artifactPath}`);
  }

  const rawText = fs.readFileSync(sigPath, "utf8");
  const { normalized, base64 } = parseAndEncodeMinisignSig(rawText);
  return { sigPath, normalized, base64 };
}

/**
 * Builds `latest.json`, merging existing `platforms` entries when `existingManifest.version === version`
 * unless `replacePlatforms === true`, while enforcing strict URL pinning on every retained platform entry.
 */
export function buildLatestManifest({
  version,
  notes,
  pubDate,
  platformKey = "windows-x86_64",
  platformEntry,
  existingManifest = null,
  replacePlatforms = false,
}) {
  if (!SEMVER_RE.test(version)) {
    throw new Error(`Invalid SemVer version '${version}' (expected X.Y.Z)`);
  }
  if (!platformEntry || typeof platformEntry.url !== "string" || !isPinnedMyGigaUrl(platformEntry.url)) {
    throw new Error(`update_unpinned_host: platform '${platformKey}' URL failed pinning validation`);
  }
  if (typeof platformEntry.signature !== "string" || platformEntry.signature.trim().length === 0) {
    throw new Error(`Missing Base64 Minisign signature for platform '${platformKey}'`);
  }

  const mergedPlatforms = {};
  if (
    !replacePlatforms &&
    existingManifest &&
    typeof existingManifest === "object" &&
    existingManifest.version === version &&
    existingManifest.platforms &&
    typeof existingManifest.platforms === "object"
  ) {
    for (const [k, v] of Object.entries(existingManifest.platforms)) {
      if (
        k !== platformKey &&
        v &&
        typeof v.url === "string" &&
        typeof v.signature === "string" &&
        v.signature.trim().length > 0 &&
        isPinnedMyGigaUrl(v.url)
      ) {
        mergedPlatforms[k] = {
          signature: v.signature.trim(),
          url: v.url,
        };
      }
    }
  }

  mergedPlatforms[platformKey] = {
    signature: platformEntry.signature.trim(),
    url: platformEntry.url,
  };

  return {
    version,
    notes: typeof notes === "string" ? notes : "",
    pub_date: pubDate || new Date().toISOString(),
    platforms: mergedPlatforms,
  };
}

function readDefaultDesktopVersion(repoRoot = REPO_ROOT) {
  const cargoPath = path.join(repoRoot, "apps", "desktop", "Cargo.toml");
  const text = fs.readFileSync(cargoPath, "utf8");
  const match = text.match(/^version\s*=\s*"(\d+\.\d+\.\d+)"/m);
  if (!match) {
    throw new Error(`Could not extract version from ${cargoPath}`);
  }
  return match[1];
}

export function parseDeployArgs(argv, repoRoot = REPO_ROOT) {
  let channel = "release";
  let notes = "Stability improvements and performance optimizations.";
  let version = "";
  let binaryPath = "";
  let installerPath = "";
  let noInstaller = false;
  let replacePlatforms = false;
  let pubDate = "";

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--channel" && argv[i + 1]) {
      channel = argv[++i].trim().toLowerCase();
    } else if (arg === "--notes" && argv[i + 1] !== undefined) {
      notes = argv[++i];
    } else if (arg === "--version" && argv[i + 1]) {
      version = argv[++i].trim().replace(/^v/, "");
    } else if (arg === "--binary" && argv[i + 1]) {
      binaryPath = argv[++i];
    } else if (arg === "--installer" && argv[i + 1]) {
      installerPath = argv[++i];
    } else if (arg === "--no-installer") {
      noInstaller = true;
    } else if (arg === "--replace-platforms") {
      replacePlatforms = true;
    } else if (arg === "--pub-date" && argv[i + 1]) {
      pubDate = argv[++i];
    } else if (arg === "--help" || arg === "-h") {
      console.log(
        "Usage: node tools/deploy_updates.mjs [--channel release|ptb|canary] [--version X.Y.Z] [--notes \"...\"] [--binary <exe>] [--installer <setup.exe>] [--replace-platforms]"
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown or incomplete CLI flag: ${arg}`);
    }
  }

  if (!ALLOWED_CHANNELS.includes(channel)) {
    throw new Error(`Invalid --channel '${channel}' (expected ${ALLOWED_CHANNELS.join("|")})`);
  }
  const resolvedVersion = version || readDefaultDesktopVersion(repoRoot);
  if (!SEMVER_RE.test(resolvedVersion)) {
    throw new Error(`Invalid --version '${resolvedVersion}' (expected X.Y.Z)`);
  }

  const resolvedBinary =
    binaryPath ||
    [path.join(repoRoot, "dist", "MyGiga.exe"), path.join(repoRoot, "target", "release", "MyGiga.exe")].find((p) =>
      fs.existsSync(p)
    ) ||
    path.join(repoRoot, "dist", "MyGiga.exe");

  let resolvedInstaller = null;
  if (!noInstaller) {
    if (installerPath) {
      resolvedInstaller = installerPath;
    } else {
      const candidateSetup = [
        path.join(repoRoot, "dist", "MyGiga-Setup.exe"),
        path.join(repoRoot, "target", "installer_build", "release", "MyGiga-Setup.exe"),
      ].find((p) => fs.existsSync(p));
      resolvedInstaller = candidateSetup ?? null;
    }
  }

  return {
    channel,
    notes,
    version: resolvedVersion,
    binaryPath: resolvedBinary,
    installerPath: resolvedInstaller,
    replacePlatforms,
    pubDate: pubDate || new Date().toISOString(),
  };
}

async function fetchExistingManifestIfAny(manifestUrl, fetchImpl = fetch) {
  try {
    const res = await fetchImpl(`${manifestUrl}?precheck=${Date.now()}`, {
      headers: { "Cache-Control": "no-cache, no-store, must-revalidate", Pragma: "no-cache" },
    });
    if (res.status === 404) {
      return null;
    }
    if (!res.ok) {
      return null;
    }
    return await res.json();
  } catch {
    return null;
  }
}

/**
 * Re-reads `https://cdn.seaow.com/updates/mygiga/<channel>/latest.json?verify=<timestamp>` publicly
 * and verifies bit-for-bit SHA-256 + exact byte length of the served binary against `localBinaryPath`.
 */
export async function verifyPublishedReleasePublicly({
  channel,
  version,
  localBinaryPath,
  expectedBinaryUrl,
  publicOrigin = DEFAULT_PUBLIC_ORIGIN,
  fetchImpl = fetch,
}) {
  const origin = validatePublicOrigin(publicOrigin);
  const localSize = fs.statSync(localBinaryPath).size;
  const localSha256 = sha256FileHex(localBinaryPath);

  const verifyUrl = `${origin}updates/mygiga/${channel}/latest.json?verify=${Date.now()}`;
  if (!isPinnedMyGigaUrl(verifyUrl)) {
    throw new Error(`update_unpinned_host: verification URL rejected: ${verifyUrl}`);
  }

  const manifestRes = await fetchImpl(verifyUrl, {
    headers: { "Cache-Control": "no-cache, no-store, must-revalidate", Pragma: "no-cache" },
  });
  if (!manifestRes.ok) {
    throw new Error(`Public manifest verification failed with HTTP ${manifestRes.status} (${verifyUrl})`);
  }

  const liveManifest = await manifestRes.json();
  if (liveManifest.version !== version) {
    throw new Error(`CDN latest.json version mismatch: expected ${version}, got ${liveManifest.version}`);
  }
  const winTarget = liveManifest?.platforms?.["windows-x86_64"];
  if (!winTarget || winTarget.url !== expectedBinaryUrl || !isPinnedMyGigaUrl(winTarget.url)) {
    throw new Error(`CDN latest.json platform URL mismatch: expected ${expectedBinaryUrl}, got ${winTarget?.url}`);
  }

  const binRes = await fetchImpl(winTarget.url, {
    headers: { "Cache-Control": "no-cache, no-store, must-revalidate", Pragma: "no-cache" },
  });
  if (!binRes.ok) {
    throw new Error(`Public binary verification failed with HTTP ${binRes.status} (${winTarget.url})`);
  }

  const remoteBuf = Buffer.from(await binRes.arrayBuffer());
  if (remoteBuf.length !== localSize) {
    throw new Error(`CDN binary size mismatch: expected ${localSize} bytes, got ${remoteBuf.length} bytes`);
  }
  const remoteSha256 = sha256BufferHex(remoteBuf);
  if (remoteSha256 !== localSha256) {
    throw new Error(`CDN binary SHA-256 mismatch: expected ${localSha256}, got ${remoteSha256}`);
  }

  return { verified: true, url: winTarget.url, sizeBytes: localSize, sha256: localSha256 };
}

/**
 * Full release deployment pipeline with injectable `publishFn`, `fetchImpl`, and `signOptions`.
 */
export async function deployRelease({
  channel,
  version,
  notes,
  pubDate,
  binaryPath,
  installerPath = null,
  replacePlatforms = false,
  env = process.env,
  publishFn = (params) => publishFileAtomicSsh({ ...params, env }),
  fetchImpl = fetch,
  signOptions = {},
}) {
  const publicOrigin = validatePublicOrigin((env.SEAOW_PUBLIC_ORIGIN ?? DEFAULT_PUBLIC_ORIGIN).trim());
  const binSig = ensureArtifactSignature(binaryPath, { env, ...signOptions });

  const uploadedKeys = [];

  // 1. Versioned main executable + detached .sig
  const binKey = `updates/mygiga/${channel}/${version}/mygiga-windows-x64.exe`;
  const binSigKey = `${binKey}.sig`;
  const { publicUrl: binPublicUrl } = resolveRemoteTarget(binKey, { publicOrigin });

  publishFn({ localFile: binaryPath, remoteKey: binKey });
  uploadedKeys.push(binKey);
  publishFn({ localFile: binSig.sigPath, remoteKey: binSigKey });
  uploadedKeys.push(binSigKey);

  // 2. Optional versioned + stable latest installer (+ .sig)
  if (installerPath && fs.existsSync(installerPath)) {
    const setupSig = ensureArtifactSignature(installerPath, { env, ...signOptions });
    const versionedSetupKey = `updates/mygiga/${channel}/${version}/MyGiga_${version}_x64-setup.exe`;
    const latestSetupKey = `updates/mygiga/${channel}/MyGiga_latest_x64-setup.exe`;

    publishFn({ localFile: installerPath, remoteKey: versionedSetupKey });
    uploadedKeys.push(versionedSetupKey);
    publishFn({ localFile: setupSig.sigPath, remoteKey: `${versionedSetupKey}.sig` });
    uploadedKeys.push(`${versionedSetupKey}.sig`);

    publishFn({ localFile: installerPath, remoteKey: latestSetupKey });
    uploadedKeys.push(latestSetupKey);
    publishFn({ localFile: setupSig.sigPath, remoteKey: `${latestSetupKey}.sig` });
    uploadedKeys.push(`${latestSetupKey}.sig`);
  }

  // 3. Strictly LAST: updates/mygiga/<channel>/latest.json
  const latestKey = `updates/mygiga/${channel}/latest.json`;
  const { publicUrl: latestPublicUrl } = resolveRemoteTarget(latestKey, { publicOrigin });
  const existingManifest = replacePlatforms ? null : await fetchExistingManifestIfAny(latestPublicUrl, fetchImpl);

  const manifest = buildLatestManifest({
    version,
    notes,
    pubDate,
    platformKey: "windows-x86_64",
    platformEntry: {
      signature: binSig.base64,
      url: binPublicUrl,
    },
    existingManifest,
    replacePlatforms,
  });

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "mygiga_deploy_"));
  const tmpManifestPath = path.join(tmpDir, "latest.json");
  try {
    fs.writeFileSync(tmpManifestPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
    publishFn({ localFile: tmpManifestPath, remoteKey: latestKey });
    uploadedKeys.push(latestKey);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }

  // 4. Post-publication bit-for-bit public CDN verification
  const verification = await verifyPublishedReleasePublicly({
    channel,
    version,
    localBinaryPath: binaryPath,
    expectedBinaryUrl: binPublicUrl,
    publicOrigin,
    fetchImpl,
  });

  return { manifest, uploadedKeys, verification };
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === path.resolve(__filename);
if (isMain) {
  const opts = parseDeployArgs(process.argv.slice(2));
  deployRelease(opts)
    .then((res) => {
      console.log(
        `Deployed MyGiga v${opts.version} (${opts.channel}) -> ${res.verification.url} [SHA-256: ${res.verification.sha256}]`
      );
    })
    .catch((err) => {
      console.error(`Deploy failed: ${err.message}`);
      process.exit(1);
    });
}
