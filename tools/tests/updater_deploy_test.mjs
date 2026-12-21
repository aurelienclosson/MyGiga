/**
 * Automated Node.js unit test suite for `tools/publish_updates_ssh.mjs` and `tools/deploy_updates.mjs`.
 *
 * Covers:
 *   1. SSH deployment path validation (rejects `..`, `\`, `%`, `//`, `\0`, non-ASCII, and keys outside `updates/mygiga/<channel>/`)
 *   2. Strict `cdn.seaow.com` origin & URL pinning validation
 *   3. Exact 3-step atomic SSH/SCP upload command sequence (`mkdir -p` -> `scp .part.<pid>.<rand>` -> `chmod 0664 && mv -f`)
 *   4. Multi-platform `latest.json` merge vs `--replace-platforms` + strict publication order (`latest.json` uploaded last)
 *   5. Post-publish public SHA-256 + byte-size verification & tamper detection
 */

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  buildLatestManifest,
  deployRelease,
  ensureArtifactSignature,
  parseAndEncodeMinisignSig,
  sha256BufferHex,
} from "../deploy_updates.mjs";
import {
  isPinnedMyGigaUrl,
  publishFileAtomicSsh,
  resolveRemoteTarget,
  validatePublicOrigin,
  validateUpdateRemoteKey,
} from "../publish_updates_ssh.mjs";

const SAMPLE_SIG_RAW = [
  "untrusted comment: signature from mygiga secret key",
  "RUQ/2t5q6fsdSBWA/aTZu2yqn9ySW2L15E5ZRbyajoO8yqOhwII0eony0kMigQrTuNdz6GFeF2y2HXqLUNTk8VIRlWAEVX1lLgI=",
  "trusted comment: timestamp:1766232000\tfile:mygiga-windows-x64.exe\tversion:2.1.0",
  "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA==",
].join("\n") + "\n";

test("parseAndEncodeMinisignSig accepts both prehashed ED (RU...) and legacy Ed (RW...) blocks", () => {
  const prehashed = parseAndEncodeMinisignSig(SAMPLE_SIG_RAW);
  assert.ok(prehashed.normalized.includes("\nRUQ/"));
  assert.ok(prehashed.base64.length > 0);

  const legacyRaw = SAMPLE_SIG_RAW.replace("\nRUQ/", "\nRWQ/");
  const legacy = parseAndEncodeMinisignSig(legacyRaw);
  assert.ok(legacy.normalized.includes("\nRWQ/"));

  assert.throws(
    () => parseAndEncodeMinisignSig("untrusted comment: bad\nXXinvalid\ntrusted comment: t\nsig\n"),
    /Malformed Minisign/
  );
});

test("SSH remote key security accepts valid MyGiga channel keys and rejects traversals or other apps", () => {
  assert.equal(
    validateUpdateRemoteKey("updates/mygiga/release/2.0.1/mygiga-windows-x64.exe"),
    "updates/mygiga/release/2.0.1/mygiga-windows-x64.exe"
  );
  assert.equal(
    validateUpdateRemoteKey("updates/mygiga/ptb/latest.json"),
    "updates/mygiga/ptb/latest.json"
  );
  assert.equal(
    validateUpdateRemoteKey("updates/mygiga/canary/MyGiga_latest_x64-setup.exe.sig"),
    "updates/mygiga/canary/MyGiga_latest_x64-setup.exe.sig"
  );

  const forbiddenKeys = [
    "",
    "/updates/mygiga/release/latest.json",
    "updates/mygiga/release/",
    "updates/mygiga/../release/latest.json",
    "updates/mygiga/release/../../etc/passwd",
    "updates/mygiga/release\\2.0.1\\app.exe",
    "updates/mygiga//release/latest.json",
    "updates/mygiga/release/%2e%2e/latest.json",
    "updates/mygiga/release/app%20name.exe",
    "updates/mygiga/release/bad\0file.exe",
    "updates/mygiga/release/bad$shell.exe",
    "updates/mygiga/unknown_channel/latest.json",
    // Seaow Music path must be rejected by MyGiga publisher!
    "updates/release/latest.json",
    "updates/music/release/latest.json",
  ];

  for (const bad of forbiddenKeys) {
    assert.throws(() => validateUpdateRemoteKey(bad), /Invalid|Forbidden|Unsupported|must/, `expected '${bad}' to fail`);
  }

  const target = resolveRemoteTarget("updates/mygiga/release/2.0.1/mygiga-windows-x64.exe");
  assert.equal(target.remotePath, "/opt/seaow/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe");
  assert.equal(target.remoteDir, "/opt/seaow/updates/mygiga/release/2.0.1");
  assert.equal(target.publicUrl, "https://cdn.seaow.com/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe");
});

test("Public origin and URL pinning enforce https://cdn.seaow.com/updates/mygiga/ exclusively", () => {
  assert.equal(validatePublicOrigin("https://cdn.seaow.com/"), "https://cdn.seaow.com/");
  assert.throws(() => validatePublicOrigin("http://cdn.seaow.com/"), /update_unpinned_host/);
  assert.throws(() => validatePublicOrigin("https://cdn.seaow.com:8443/"), /update_unpinned_host/);
  assert.throws(() => validatePublicOrigin("https://evil.com/"), /update_unpinned_host/);
  assert.throws(() => validatePublicOrigin("https://user:pass@cdn.seaow.com/"), /update_unpinned_host/);

  assert.equal(isPinnedMyGigaUrl("https://cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe"), true);
  assert.equal(isPinnedMyGigaUrl("http://cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe"), false);
  assert.equal(isPinnedMyGigaUrl("https://cdn.seaow.com:8443/updates/mygiga/release/1.0.0/app.exe"), false);
  assert.equal(isPinnedMyGigaUrl("https://user:pass@cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe"), false);
  assert.equal(isPinnedMyGigaUrl("https://cdn.seaow.com/updates/release/1.0.0/app.exe"), false);
});

test("publishFileAtomicSsh executes the exact 3-step atomic mkdir -> scp .part -> chmod 0664 && mv -f sequence", () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "mygiga_ssh_ut_"));
  try {
    const localArtifact = path.join(tmpDir, "mygiga-windows-x64.exe");
    fs.writeFileSync(localArtifact, Buffer.from("MZ_FAKE_MYGIGA_BINARY"));

    const calls = [];
    const res = publishFileAtomicSsh({
      localFile: localArtifact,
      remoteKey: "updates/mygiga/release/2.0.1/mygiga-windows-x64.exe",
      env: {
        SEAOW_DEPLOY_USER: "seaowdeploy",
        SEAOW_DEPLOY_HOST: "seaow",
        SEAOW_DEPLOY_DIR: "/opt/seaow/updates",
        SEAOW_PUBLIC_ORIGIN: "https://cdn.seaow.com/",
      },
      pid: 4242,
      randHex: "deadbeefcafebabe",
      runner: (bin, args) => calls.push({ bin, args }),
    });

    assert.equal(calls.length, 3);
    assert.deepEqual(calls[0], {
      bin: "ssh",
      args: [
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=15",
        "seaowdeploy@seaow",
        "mkdir -p '/opt/seaow/updates/mygiga/release/2.0.1'",
      ],
    });
    assert.deepEqual(calls[1], {
      bin: "scp",
      args: [
        "-q",
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=15",
        localArtifact,
        "seaowdeploy@seaow:/opt/seaow/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe.part.4242.deadbeefcafebabe",
      ],
    });
    assert.deepEqual(calls[2], {
      bin: "ssh",
      args: [
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=15",
        "seaowdeploy@seaow",
        "chmod 0664 '/opt/seaow/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe.part.4242.deadbeefcafebabe' && mv -f '/opt/seaow/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe.part.4242.deadbeefcafebabe' '/opt/seaow/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe'",
      ],
    });
    assert.equal(res.publicUrl, "https://cdn.seaow.com/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe");
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("buildLatestManifest merges multi-platform entries for same version and respects --replace-platforms", () => {
  const existing = {
    version: "2.0.1",
    notes: "Old notes",
    pub_date: "2026-12-19T10:00:00Z",
    platforms: {
      "linux-x86_64": {
        signature: "bGludXhfc2lnX2I2NA==",
        url: "https://cdn.seaow.com/updates/mygiga/release/2.0.1/mygiga-linux-x86_64",
      },
      // Any unpinned entry inside existing manifest must be stripped automatically!
      "darwin-x86_64": {
        signature: "YmFk",
        url: "https://evil.example.com/updates/mygiga/release/2.0.1/mygiga-mac",
      },
    },
  };

  const merged = buildLatestManifest({
    version: "2.0.1",
    notes: "Release 2.0.1",
    pubDate: "2026-12-20T12:00:00Z",
    platformKey: "windows-x86_64",
    platformEntry: {
      signature: "d2luX3NpZ19iNjQ=",
      url: "https://cdn.seaow.com/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe",
    },
    existingManifest: existing,
    replacePlatforms: false,
  });

  assert.deepEqual(Object.keys(merged.platforms).sort(), ["linux-x86_64", "windows-x86_64"]);
  assert.equal(merged.platforms["linux-x86_64"].signature, "bGludXhfc2lnX2I2NA==");
  assert.equal(merged.platforms["windows-x86_64"].signature, "d2luX3NpZ19iNjQ=");

  // With replacePlatforms = true, only windows-x86_64 remains
  const replaced = buildLatestManifest({
    version: "2.0.1",
    notes: "Release 2.0.1",
    pubDate: "2026-12-20T12:00:00Z",
    platformKey: "windows-x86_64",
    platformEntry: {
      signature: "d2luX3NpZ19iNjQ=",
      url: "https://cdn.seaow.com/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe",
    },
    existingManifest: existing,
    replacePlatforms: true,
  });
  assert.deepEqual(Object.keys(replaced.platforms), ["windows-x86_64"]);

  // When bumping to a newer version 2.0.2, older 2.0.1 platforms are not carried over
  const bumped = buildLatestManifest({
    version: "2.0.2",
    notes: "v2.0.2",
    pubDate: "2026-12-20T13:00:00Z",
    platformKey: "windows-x86_64",
    platformEntry: {
      signature: "d2luX3NpZ18yMDI=",
      url: "https://cdn.seaow.com/updates/mygiga/release/2.0.2/mygiga-windows-x64.exe",
    },
    existingManifest: existing,
    replacePlatforms: false,
  });
  assert.deepEqual(Object.keys(bumped.platforms), ["windows-x86_64"]);
});

test("deployRelease enforces strict upload order (latest.json last) and post-publish SHA-256 verification", async () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "mygiga_deploy_ut_"));
  try {
    const binBytes = Buffer.from("MZ_MYGIGA_SIGNED_RELEASE_EXE_2_0_1");
    const setupBytes = Buffer.from("MZ_MYGIGA_SIGNED_SETUP_EXE_2_0_1");
    const binPath = path.join(tmpDir, "MyGiga.exe");
    const setupPath = path.join(tmpDir, "MyGiga-Setup.exe");
    fs.writeFileSync(binPath, binBytes);
    fs.writeFileSync(setupPath, setupBytes);

    // Pre-existing fresh .sig files (mtime >= binary)
    fs.writeFileSync(`${binPath}.sig`, SAMPLE_SIG_RAW, "utf8");
    fs.writeFileSync(`${setupPath}.sig`, SAMPLE_SIG_RAW, "utf8");

    const sigCheck = ensureArtifactSignature(binPath, { seaowSignBin: null, env: {} });
    assert.ok(sigCheck.base64.length > 40);

    const published = new Map();
    const uploadOrder = [];

    const mockPublish = ({ localFile, remoteKey }) => {
      uploadOrder.push(remoteKey);
      published.set(remoteKey, fs.readFileSync(localFile));
    };

    const mockFetch = async (url) => {
      const parsed = new URL(url);
      const key = parsed.pathname.slice(1);
      if (!published.has(key)) {
        return { ok: false, status: 404 };
      }
      const data = published.get(key);
      return {
        ok: true,
        status: 200,
        json: async () => JSON.parse(data.toString("utf8")),
        arrayBuffer: async () => data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength),
      };
    };

    const outcome = await deployRelease({
      channel: "release",
      version: "2.0.1",
      notes: "Thermal and fan curve fixes",
      pubDate: "2026-12-20T12:00:00Z",
      binaryPath: binPath,
      installerPath: setupPath,
      env: { SEAOW_PUBLIC_ORIGIN: "https://cdn.seaow.com/" },
      publishFn: mockPublish,
      fetchImpl: mockFetch,
      signOptions: { seaowSignBin: null },
    });

    assert.deepEqual(uploadOrder, [
      "updates/mygiga/release/2.0.1/mygiga-windows-x64.exe",
      "updates/mygiga/release/2.0.1/mygiga-windows-x64.exe.sig",
      "updates/mygiga/release/2.0.1/MyGiga_2.0.1_x64-setup.exe",
      "updates/mygiga/release/2.0.1/MyGiga_2.0.1_x64-setup.exe.sig",
      "updates/mygiga/release/MyGiga_latest_x64-setup.exe",
      "updates/mygiga/release/MyGiga_latest_x64-setup.exe.sig",
      "updates/mygiga/release/latest.json",
    ]);
    assert.equal(uploadOrder.at(-1), "updates/mygiga/release/latest.json");
    assert.equal(outcome.verification.sha256, sha256BufferHex(binBytes));

    // Verify post-publish check immediately catches a 1-byte corrupted CDN binary!
    const corruptedFetch = async (url) => {
      const parsed = new URL(url);
      const key = parsed.pathname.slice(1);
      const data = Buffer.from(published.get(key));
      if (key.endsWith(".exe")) {
        data[0] ^= 0xff;
      }
      return {
        ok: true,
        status: 200,
        json: async () => JSON.parse(data.toString("utf8")),
        arrayBuffer: async () => data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength),
      };
    };

    await assert.rejects(
      () =>
        deployRelease({
          channel: "release",
          version: "2.0.1",
          notes: "Thermal and fan curve fixes",
          pubDate: "2026-12-20T12:00:00Z",
          binaryPath: binPath,
          installerPath: null,
          env: { SEAOW_PUBLIC_ORIGIN: "https://cdn.seaow.com/" },
          publishFn: mockPublish,
          fetchImpl: corruptedFetch,
          signOptions: { seaowSignBin: null },
        }),
      /SHA-256 mismatch/
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
