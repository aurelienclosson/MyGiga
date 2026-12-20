#!/usr/bin/env node
/**
 * Atomic Zero-Trust SSH/SCP artifact publisher for `MyGiga` updates on `cdn.seaow.com`.
 *
 * Environment variables:
 *   - SEAOW_DEPLOY_USER   (required for live upload, e.g. "deploy")
 *   - SEAOW_DEPLOY_HOST   (required for live upload, e.g. "seaow")
 *   - SEAOW_DEPLOY_DIR    (optional, defaults to "/opt/seaow/updates")
 *   - SEAOW_PUBLIC_ORIGIN (optional, defaults to "https://cdn.seaow.com/", strict allowlist: cdn.seaow.com)
 */

import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const ALLOWED_CHANNELS = Object.freeze(["release", "ptb", "canary"]);
export const ALLOWED_PUBLIC_HOST = "cdn.seaow.com";
export const DEFAULT_DEPLOY_DIR = "/opt/seaow/updates";
export const DEFAULT_PUBLIC_ORIGIN = "https://cdn.seaow.com/";

const SEGMENT_RE = /^[A-Za-z0-9._-]+$/;
const USER_RE = /^[A-Za-z0-9._-]+$/;
const HOST_RE = /^[A-Za-z0-9.-]+$/;

/**
 * Validates and normalizes `SEAOW_PUBLIC_ORIGIN` (strictly `https://cdn.seaow.com/` on default port 443).
 */
export function validatePublicOrigin(rawOrigin = DEFAULT_PUBLIC_ORIGIN) {
  if (typeof rawOrigin !== "string" || rawOrigin.trim() !== rawOrigin || rawOrigin.length === 0) {
    throw new Error("update_unpinned_host: invalid SEAOW_PUBLIC_ORIGIN");
  }
  if (rawOrigin.includes("@") || rawOrigin.includes("\\")) {
    throw new Error("update_unpinned_host: credentials or backslashes forbidden in SEAOW_PUBLIC_ORIGIN");
  }
  let parsed;
  try {
    parsed = new URL(rawOrigin);
  } catch {
    throw new Error(`update_unpinned_host: malformed origin '${rawOrigin}'`);
  }
  if (
    parsed.protocol !== "https:" ||
    parsed.hostname.toLowerCase() !== ALLOWED_PUBLIC_HOST ||
    parsed.port !== "" ||
    parsed.username !== "" ||
    parsed.password !== "" ||
    parsed.search !== "" ||
    parsed.hash !== "" ||
    (parsed.pathname !== "/" && parsed.pathname !== "")
  ) {
    throw new Error(`update_unpinned_host: SEAOW_PUBLIC_ORIGIN must be https://${ALLOWED_PUBLIC_HOST}/`);
  }
  return DEFAULT_PUBLIC_ORIGIN;
}

/**
 * Validates a full public update URL against `MyGiga`'s 5 strict pinning rules.
 */
export function isPinnedMyGigaUrl(rawUrl) {
  if (
    typeof rawUrl !== "string" ||
    rawUrl.length === 0 ||
    rawUrl.trim() !== rawUrl ||
    rawUrl.includes("\\") ||
    rawUrl.includes("#") ||
    /[\x00-\x1f\x7f]/.test(rawUrl)
  ) {
    return false;
  }
  const schemeSplit = rawUrl.indexOf("://");
  if (schemeSplit <= 0) {
    return false;
  }
  const scheme = rawUrl.slice(0, schemeSplit);
  if (scheme.toLowerCase() !== "https") {
    return false;
  }
  const rest = rawUrl.slice(schemeSplit + 3);
  const slashIdx = rest.indexOf("/");
  if (slashIdx <= 0) {
    return false;
  }
  const authority = rest.slice(0, slashIdx);
  if (authority.includes("@") || authority.includes(":") || authority.toLowerCase() !== ALLOWED_PUBLIC_HOST) {
    return false;
  }
  const pathAndQuery = rest.slice(slashIdx);
  const [pathname, query] = pathAndQuery.split("?");
  if (
    !pathname.startsWith("/updates/mygiga/") ||
    pathname.length <= "/updates/mygiga/".length ||
    pathname.includes("//") ||
    pathname.includes("%") ||
    pathname.endsWith("/")
  ) {
    return false;
  }
  const relKey = pathname.slice(1);
  try {
    validateUpdateRemoteKey(relKey);
  } catch {
    return false;
  }
  if (query !== undefined && (query.length === 0 || query.includes("..") || !/^[A-Za-z0-9=&_.-]+$/.test(query))) {
    return false;
  }
  return true;
}

/**
 * Strictly validates a remote object key:
 * - Must start with `updates/mygiga/<release|ptb|canary>/`
 * - Rejects `..`, `\`, `//`, `%`, `\0`, leading/trailing `/`, and any character outside `[A-Za-z0-9._-]`
 */
export function validateUpdateRemoteKey(remoteKey) {
  if (typeof remoteKey !== "string" || remoteKey.length === 0) {
    throw new Error("Invalid remote key: non-empty string required");
  }
  if (
    remoteKey.includes("\0") ||
    remoteKey.includes("\\") ||
    remoteKey.includes("//") ||
    remoteKey.includes("%") ||
    remoteKey.includes("..") ||
    remoteKey.startsWith("/") ||
    remoteKey.endsWith("/")
  ) {
    throw new Error(`Forbidden characters or traversal in remote key: '${remoteKey}'`);
  }

  const segments = remoteKey.split("/");
  if (segments.length < 4) {
    throw new Error(`Remote key must match updates/mygiga/<channel>/<artifact>: '${remoteKey}'`);
  }
  for (const seg of segments) {
    if (!seg || seg === "." || seg === ".." || !SEGMENT_RE.test(seg)) {
      throw new Error(`Invalid segment '${seg}' in remote key '${remoteKey}'`);
    }
  }
  if (segments[0] !== "updates" || segments[1] !== "mygiga") {
    throw new Error(`Remote key must start with updates/mygiga/<channel>/: '${remoteKey}'`);
  }
  if (!ALLOWED_CHANNELS.includes(segments[2])) {
    throw new Error(
      `Unsupported MyGiga channel '${segments[2]}' in '${remoteKey}' (expected ${ALLOWED_CHANNELS.join("|")})`
    );
  }
  return remoteKey;
}

/**
 * Validates `SEAOW_DEPLOY_DIR` (absolute POSIX directory path without shell metacharacters or traversal).
 */
export function validateDeployDir(rawDir = DEFAULT_DEPLOY_DIR) {
  if (
    typeof rawDir !== "string" ||
    rawDir.length === 0 ||
    !rawDir.startsWith("/") ||
    rawDir.includes("\0") ||
    rawDir.includes("\\") ||
    rawDir.includes("//") ||
    rawDir.includes("..") ||
    rawDir.includes("'") ||
    rawDir.includes('"')
  ) {
    throw new Error(`Invalid SEAOW_DEPLOY_DIR: '${rawDir}'`);
  }
  const trimmed = rawDir.length > 1 ? rawDir.replace(/\/+$/, "") : rawDir;
  const parts = trimmed.split("/").filter(Boolean);
  for (const part of parts) {
    if (part === "." || part === ".." || !SEGMENT_RE.test(part)) {
      throw new Error(`Invalid directory segment '${part}' in SEAOW_DEPLOY_DIR '${rawDir}'`);
    }
  }
  return trimmed;
}

/**
 * Resolves the exact remote POSIX file path, remote parent directory, and public CDN URL for `remoteKey`.
 */
export function resolveRemoteTarget(remoteKey, options = {}) {
  const validKey = validateUpdateRemoteKey(remoteKey);
  const deployDir = validateDeployDir(options.deployDir ?? DEFAULT_DEPLOY_DIR);
  const publicOrigin = validatePublicOrigin(options.publicOrigin ?? DEFAULT_PUBLIC_ORIGIN);

  const relativeUnderUpdates = validKey.slice("updates/".length);
  const remotePath = deployDir.endsWith("/updates")
    ? path.posix.join(deployDir, relativeUnderUpdates)
    : path.posix.join(deployDir, validKey);
  const remoteDir = path.posix.dirname(remotePath);
  const publicUrl = `${publicOrigin}${validKey}`;

  if (!isPinnedMyGigaUrl(publicUrl)) {
    throw new Error(`update_unpinned_host: resolved public URL failed pinning check: ${publicUrl}`);
  }

  return { remoteKey: validKey, remoteDir, remotePath, publicUrl };
}

/**
 * Reads and validates SSH deployment configuration from environment variables.
 */
export function readSshDeployConfig(env = process.env) {
  const user = (env.SEAOW_DEPLOY_USER ?? "").trim();
  const host = (env.SEAOW_DEPLOY_HOST ?? "").trim();
  const deployDir = validateDeployDir((env.SEAOW_DEPLOY_DIR ?? DEFAULT_DEPLOY_DIR).trim());
  const publicOrigin = validatePublicOrigin((env.SEAOW_PUBLIC_ORIGIN ?? DEFAULT_PUBLIC_ORIGIN).trim());

  if (!user || !USER_RE.test(user) || user.startsWith("-")) {
    throw new Error("SEAOW_DEPLOY_USER is missing or invalid");
  }
  if (!host || !HOST_RE.test(host) || host.startsWith("-") || host.includes("..")) {
    throw new Error("SEAOW_DEPLOY_HOST is missing or invalid");
  }
  return { user, host, deployDir, publicOrigin };
}

function defaultCommandRunner(bin, args) {
  execFileSync(bin, args, { stdio: ["ignore", "pipe", "pipe"] });
}

/**
 * Uploads `localFile` to `remoteKey` on `seaow` via a 100% atomic 3-step SSH/SCP rename transaction:
 *   1. ssh -o BatchMode=yes -o ConnectTimeout=15 <user>@<host> "mkdir -p '<remoteDir>'"
 *   2. scp -q -o BatchMode=yes -o ConnectTimeout=15 <localFile> <user>@<host>:<remotePath>.part.<pid>.<randHex>
 *   3. ssh -o BatchMode=yes -o ConnectTimeout=15 <user>@<host> "chmod 0664 '<remoteTmp>' && mv -f '<remoteTmp>' '<remotePath>'"
 */
export function publishFileAtomicSsh({
  localFile,
  remoteKey,
  env = process.env,
  runner = defaultCommandRunner,
  pid = process.pid,
  randHex = crypto.randomBytes(8).toString("hex"),
}) {
  if (typeof localFile !== "string" || localFile.length === 0) {
    throw new Error("localFile path is required");
  }
  const stat = fs.statSync(localFile);
  if (!stat.isFile() || stat.size <= 0) {
    throw new Error(`Refusing to publish missing or empty artifact: ${localFile}`);
  }
  if (!/^[0-9a-fA-F]{8,32}$/.test(randHex)) {
    throw new Error("Invalid randHex token for atomic temporary upload");
  }

  const cfg = readSshDeployConfig(env);
  const { remoteDir, remotePath, publicUrl } = resolveRemoteTarget(remoteKey, {
    deployDir: cfg.deployDir,
    publicOrigin: cfg.publicOrigin,
  });

  const targetHost = `${cfg.user}@${cfg.host}`;
  const remoteTmp = `${remotePath}.part.${pid}.${randHex}`;

  runner("ssh", ["-o", "BatchMode=yes", "-o", "ConnectTimeout=15", targetHost, `mkdir -p '${remoteDir}'`]);

  try {
    runner("scp", ["-q", "-o", "BatchMode=yes", "-o", "ConnectTimeout=15", localFile, `${targetHost}:${remoteTmp}`]);
    runner("ssh", [
      "-o",
      "BatchMode=yes",
      "-o",
      "ConnectTimeout=15",
      targetHost,
      `chmod 0664 '${remoteTmp}' && mv -f '${remoteTmp}' '${remotePath}'`,
    ]);
  } catch (err) {
    try {
      runner("ssh", ["-o", "BatchMode=yes", "-o", "ConnectTimeout=15", targetHost, `rm -f '${remoteTmp}'`]);
    } catch {
      // Best-effort cleanup of interrupted `.part` upload.
    }
    throw err;
  }

  return { remotePath, remoteTmp, publicUrl, sizeBytes: stat.size };
}

function parseCliArgs(argv) {
  let localFile = "";
  let remoteKey = "";
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--file" && argv[i + 1]) {
      localFile = argv[++i];
    } else if (arg === "--key" && argv[i + 1]) {
      remoteKey = argv[++i];
    } else if (arg === "--help" || arg === "-h") {
      console.log("Usage: node tools/publish_updates_ssh.mjs --file <localPath> --key updates/mygiga/<channel>/<path>");
      process.exit(0);
    } else {
      throw new Error(`Unknown or incomplete argument: ${arg}`);
    }
  }
  if (!localFile || !remoteKey) {
    throw new Error("Both --file <localPath> and --key <updates/mygiga/...> are required");
  }
  return { localFile, remoteKey };
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));
if (isMain) {
  const { localFile, remoteKey } = parseCliArgs(process.argv.slice(2));
  const res = publishFileAtomicSsh({ localFile, remoteKey });
  console.log(`Published ${localFile} (${res.sizeBytes} bytes) -> ${res.remotePath} (${res.publicUrl})`);
}
