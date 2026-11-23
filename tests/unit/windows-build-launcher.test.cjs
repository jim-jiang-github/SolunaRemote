const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const assert = require("node:assert/strict");

const script = path.resolve(__dirname, "../../scripts/build-windows-local.ps1");
const windows = process.platform === "win32";

function validate(mode, version) {
  const args = [
    "-NoProfile",
    "-ExecutionPolicy",
    "Bypass",
    "-File",
    script,
    "-Mode",
    mode,
    "-ValidateOnly",
  ];
  if (version) args.push("-Version", version);
  const result = spawnSync("powershell.exe", args, { encoding: "utf8" });
  if (result.error) throw result.error;
  return result;
}

test(
  "local build validates each supported choice without starting a build",
  { skip: !windows },
  () => {
    for (const mode of ["installer", "embedded", "preview"]) {
      assert.equal(validate(mode).status, 0, mode);
    }
    assert.equal(validate("store", "1.0.3.0").status, 0);
    assert.equal(validate("store", "65535.65535.65535.0").status, 0);
  },
);

test(
  "local store build rejects malformed or unsupported versions",
  { skip: !windows },
  () => {
    for (const version of ["0.1.0.0", "1.2.3", "1.2.3.1", "65536.0.0.0"]) {
      assert.notEqual(validate("store", version).status, 0, version);
    }
    assert.notEqual(validate("store").status, 0);
    assert.notEqual(validate("invalid").status, 0);
  },
);

test(
  "local build routes choices to their respective build scripts and reports failures",
  { skip: !windows },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "soluna-build-test-"));
    try {
      const scripts = path.join(root, "scripts");
      const bin = path.join(root, "bin");
      fs.mkdirSync(scripts);
      fs.mkdirSync(bin);
      fs.mkdirSync(path.join(root, "node_modules", ".bin"), {
        recursive: true,
      });
      fs.copyFileSync(script, path.join(scripts, "build-windows-local.ps1"));
      fs.writeFileSync(
        path.join(root, "node_modules", ".bin", "tauri.cmd"),
        "",
      );
      for (const name of ["build-native", "prepare-host", "build-embedded"]) {
        fs.writeFileSync(
          path.join(scripts, `${name}.ps1`),
          `param([string]$OutputDirectory)\nAdd-Content -LiteralPath 'trace.txt' '${name}'\n`,
        );
      }
      fs.writeFileSync(
        path.join(scripts, "build-msix.ps1"),
        "param([switch]$Preview, [string]$OutputDirectory, [string]$IdentityName, [string]$Publisher, [string]$PublisherDisplayName, [string]$Version)\n" +
          "Add-Content -LiteralPath 'trace.txt' \"msix:$Preview`:$Version\"\n",
      );
      fs.writeFileSync(
        path.join(bin, "npm.cmd"),
        "@echo off\r\necho installer>>trace.txt\r\nmkdir src-tauri\\target\\release\\bundle\\nsis 2>nul\r\ntype nul >src-tauri\\target\\release\\bundle\\nsis\\test.exe\r\n",
      );
      const run = (mode, version) =>
        spawnSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            path.join(scripts, "build-windows-local.ps1"),
            "-Mode",
            mode,
            ...(version ? ["-Version", version] : []),
          ],
          {
            cwd: root,
            env: { ...process.env, PATH: `${bin};${process.env.PATH}` },
            input: "\n",
            encoding: "utf8",
          },
        );
      for (const [mode, version, expected] of [
        ["installer", "", ["build-native", "prepare-host", "installer"]],
        ["embedded", "", ["build-embedded"]],
        ["preview", "", ["build-native", "prepare-host", "msix:True:"]],
        [
          "store",
          "1.2.3.0",
          ["build-native", "prepare-host", "msix:False:1.2.3.0"],
        ],
      ]) {
        fs.writeFileSync(path.join(root, "trace.txt"), "");
        const result = run(mode, version);
        assert.equal(result.status, 0, `${mode}: ${result.stderr}`);
        const trace = fs.readFileSync(path.join(root, "trace.txt"), "utf8");
        assert.deepEqual(trace.trim().split(/\r?\n/), expected);
      }
      fs.writeFileSync(
        path.join(scripts, "build-native.ps1"),
        "throw 'failure'\n",
      );
      assert.notEqual(run("installer").status, 0);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);
