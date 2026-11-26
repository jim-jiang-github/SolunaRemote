const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const assert = require("node:assert/strict");

const script = path.resolve(__dirname, "../../scripts/build-windows-local.ps1");
const launcher = path.resolve(__dirname, "../../build-windows.bat");
const preparePerl = path.resolve(__dirname, "../../scripts/prepare-perl.ps1");
const windows = process.platform === "win32";

function validate(mode, version) {
  const args = [
    "-NoProfile",
    "-ExecutionPolicy",
    "Bypass",
    "-File",
    script,
    ...(mode ? ["-Mode", mode] : []),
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
      fs.copyFileSync(
        path.resolve(__dirname, "../../scripts/invoke-build-step.ps1"),
        path.join(scripts, "invoke-build-step.ps1"),
      );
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
        path.join(scripts, "tauri.ps1"),
        "param($Mode)\nAdd-Content -LiteralPath 'trace.txt' 'installer'\nNew-Item -ItemType Directory -Path 'src-tauri\\target\\x86_64-pc-windows-gnu\\release\\bundle\\nsis' -Force | Out-Null\nNew-Item -ItemType File -Path 'src-tauri\\target\\x86_64-pc-windows-gnu\\release\\bundle\\nsis\\test.exe' -Force | Out-Null\n",
      );
      fs.writeFileSync(path.join(bin, "npm.cmd"), "@echo off\r\nexit /b 0\r\n");
      const run = (mode, version) =>
        spawnSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            path.join(scripts, "build-windows-local.ps1"),
            ...(mode ? ["-Mode", mode] : []),
            ...(version ? ["-Version", version] : []),
          ],
          {
            cwd: root,
            env: { ...process.env, PATH: `${bin};${process.env.PATH}` },
            encoding: "utf8",
            timeout: 15000,
          },
        );
      for (const [mode, version, expected] of [
        [undefined, "", ["installer"]],
        ["installer", "", ["installer"]],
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
        assert.match(result.stdout, /Build mode:/);
        assert.match(result.stdout, /Output:/);
        assert.match(result.stdout, /Build completed in/);
        const trace = fs.readFileSync(path.join(root, "trace.txt"), "utf8");
        assert.deepEqual(trace.trim().split(/\r?\n/), expected);
      }
      fs.writeFileSync(
        path.join(scripts, "build-native.ps1"),
        "throw 'failure'\n",
      );
      assert.notEqual(run("preview").status, 0);
      fs.writeFileSync(
        path.join(scripts, "tauri.ps1"),
        "throw 'installer failure'\n",
      );
      assert.notEqual(run("installer").status, 0);
      fs.writeFileSync(
        path.join(scripts, "build-embedded.ps1"),
        "throw 'embedded failure'\n",
      );
      assert.notEqual(run("embedded").status, 0);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);

test(
  "batch launcher defaults to installer without opening the old build dialog",
  { skip: !windows },
  () => {
    const root = fs.mkdtempSync(
      path.join(os.tmpdir(), "soluna-launcher-test-"),
    );

    try {
      fs.mkdirSync(path.join(root, "scripts"));
      fs.copyFileSync(launcher, path.join(root, "build-windows.bat"));
      fs.copyFileSync(
        script,
        path.join(root, "scripts", "build-windows-local.ps1"),
      );
      for (const [args, mode] of [
        ["-ValidateOnly", "installer"],
        ["-Mode embedded -ValidateOnly", "embedded"],
      ]) {
        const result = spawnSync(
          process.env.ComSpec || "cmd.exe",
          ["/d", "/c", `build-windows.bat ${args}`],
          { cwd: root, encoding: "utf8", timeout: 15000 },
        );
        assert.ifError(result.error);
        assert.equal(result.status, 0, result.stderr);
        assert.match(result.stdout, new RegExp(`Validated: ${mode}`));
        assert.ok(
          result.stdout.indexOf("Starting Windows build") <
            result.stdout.indexOf("Validated:"),
        );
      }
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);

test(
  "build step reports activity during quiet commands and preserves output and failures",
  { skip: !windows },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "soluna progress "));
    try {
      const step = path.resolve(
        __dirname,
        "../../scripts/invoke-build-step.ps1",
      );
      const runner = path.join(root, "runner.ps1");
      const child = path.join(root, "child.ps1");
      fs.writeFileSync(
        runner,
        "$ErrorActionPreference = 'Stop'\n" +
          "& $args[0] -Title 'Compiling test component' -FilePath (Join-Path $PSHOME 'powershell.exe') -ArgumentList @('-NoProfile', '-File', $args[1])\n",
      );
      const run = () =>
        spawnSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            runner,
            step,
            child,
          ],
          { encoding: "utf8", timeout: 30000 },
        );
      fs.writeFileSync(
        child,
        "Write-Output 'compiler started'\nStart-Sleep -Seconds 16\nWrite-Output 'compiler finished'\n",
      );
      const result = run();
      assert.ifError(result.error);
      assert.equal(result.status, 0, result.stderr);
      assert.match(result.stdout, /compiler started/);
      assert.match(result.stdout, /Still running: Compiling test component/);
      assert.ok(
        result.stdout.indexOf("Still running:") <
          result.stdout.indexOf("compiler finished"),
      );
      assert.match(result.stdout, /Completed: Compiling test component/);
      fs.writeFileSync(
        child,
        "Write-Output 'compiler failure details'\nexit 7\n",
      );
      const failure = run();
      assert.ifError(failure.error);
      assert.notEqual(failure.status, 0);
      assert.match(failure.stdout, /compiler failure details/);
      assert.match(failure.stderr, /exit code 7/);
      assert.doesNotMatch(failure.stdout, /Completed:/);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);

test(
  "Perl preparation requires the runtime matching each target without downloading",
  { skip: !windows },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "soluna perl test "));
    try {
      for (const [target, platform, exitCode, valid] of [
        ["msvc", "MSWin32", 0, true],
        ["msvc", "cygwin", 0, false],
        ["msvc", "MSWin32", 1, false],
        ["gnu", "cygwin", 0, true],
        ["gnu", "msys", 0, true],
        ["gnu", "MSWin32", 0, false],
      ]) {
        const perl = path.join(root, "perl.cmd");
        fs.writeFileSync(
          perl,
          `@echo off\r\necho ${platform}\r\nexit /b ${exitCode}\r\n`,
        );
        const result = spawnSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            preparePerl,
            "-Target",
            target,
          ],
          {
            env: { ...process.env, OPENSSL_SRC_PERL: perl },
            encoding: "utf8",
            timeout: 15000,
          },
        );
        assert.ifError(result.error);
        assert.equal(result.status === 0, valid, result.stderr);
        if (valid) assert.equal(result.stdout.trim(), perl);
        else assert.match(result.stderr, /OPENSSL_SRC_PERL/);
        assert.doesNotMatch(result.stdout, /Preparing portable/);
      }
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);
