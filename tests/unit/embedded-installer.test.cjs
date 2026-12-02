const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

test("embedded Sunshine patches apply cleanly and reject conflicts", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "soluna-host-patch-"));
  try {
    for (const [sourcePath, patchName] of [
      ["src/platform/windows/misc.cpp", "sunshine-user-data.patch"],
      ["src/confighttp.cpp", "sunshine-session-status.patch"],
    ]) {
      const source = spawnSync(
        "git",
        [
          "-C",
          path.resolve("submodules/Sunshine"),
          "show",
          `HEAD:${sourcePath}`,
        ],
        { encoding: "utf8" },
      );
      assert.ifError(source.error);
      assert.equal(source.status, 0, source.stderr);
      const file = path.join(root, ...sourcePath.split("/"));
      fs.mkdirSync(path.dirname(file), { recursive: true });
      const patch = path.resolve("scripts/patches", patchName);
      const apply = (...args) =>
        spawnSync("git", ["apply", "--ignore-space-change", ...args, patch], {
          cwd: root,
          encoding: "utf8",
        });
      fs.writeFileSync(file, source.stdout);
      if (apply("--reverse", "--check").status === 0) {
        const result = apply("--reverse");
        assert.equal(result.status, 0, result.stderr);
      }
      const unpatchedSource = fs.readFileSync(file, "utf8");
      for (const lineEnding of ["\n", "\r\n"]) {
        fs.writeFileSync(file, unpatchedSource.replace(/\r?\n/g, lineEnding));
        for (const args of [["--check"], [], ["--reverse", "--check"]]) {
          const result = apply(...args);
          assert.equal(result.status, 0, `${args.join(" ")}: ${result.stderr}`);
        }
      }
      fs.writeFileSync(file, "conflicting source\n");
      assert.notEqual(apply("--check").status, 0);
      assert.equal(fs.readFileSync(file, "utf8"), "conflicting source\n");
    }
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test(
  "installer packages only embedded engines and rejects standalone executables",
  {
    skip: process.platform !== "win32",
  },
  () => {
    const root = fs.mkdtempSync(
      path.join(os.tmpdir(), "soluna embedded installer "),
    );
    try {
      for (const directory of ["scripts", "app", "native", "src-tauri", "bin"])
        fs.mkdirSync(path.join(root, directory));
      fs.copyFileSync(
        path.resolve("scripts/build-installer.ps1"),
        path.join(root, "scripts", "build-installer.ps1"),
      );
      for (const script of [
        "host-firewall.ps1",
        "host-firewall-check.ps1",
        "installer-firewall.ps1",
      ])
        fs.copyFileSync(
          path.resolve("app", script),
          path.join(root, "app", script),
        );
      fs.writeFileSync(
        path.join(root, "package.json"),
        JSON.stringify({ version: "0.4.0" }),
      );
      const embedded = path.join(root, "scripts", "build-embedded.ps1");
      const fixture =
        "param($OutputDirectory, $MsysRoot)\nSet-Content -LiteralPath $env:MSYS2_CAPTURE -Value $MsysRoot\nNew-Item -ItemType Directory -Path \"$OutputDirectory\\resources\\host\\assets\" -Force | Out-Null\nforeach ($name in @('solunaremote.exe', 'soluna-host.dll', 'soluna-stream.dll')) { New-Item -ItemType File -Path (Join-Path $OutputDirectory $name) | Out-Null }\nNew-Item -ItemType File -Path \"$OutputDirectory\\resources\\host\\assets\\desktop.png\" | Out-Null\n";
      fs.writeFileSync(embedded, fixture);
      fs.writeFileSync(
        path.join(root, "bin", "npx.cmd"),
        "@echo off\r\necho %*>>bundle-args.txt\r\nmkdir target\\x86_64-pc-windows-gnu\\release\\bundle\\nsis 2>nul\r\ntype nul >target\\x86_64-pc-windows-gnu\\release\\bundle\\nsis\\SolunaRemote_0.4.0_x64-setup.exe\r\n",
      );
      const run = () =>
        spawnSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            path.join(root, "scripts", "build-installer.ps1"),
          ],
          {
            cwd: root,
            env: {
              ...process.env,
              MSYS2_LOCATION: path.join(root, "MSYS2 SDK"),
              MSYS2_CAPTURE: path.join(root, "msys2-location.txt"),
              PATH: `${path.join(root, "bin")};${process.env.PATH}`,
            },
            encoding: "utf8",
            timeout: 30000,
          },
        );
      const success = run();
      assert.ifError(success.error);
      assert.equal(success.status, 0, success.stderr);
      assert.equal(
        fs.readFileSync(path.join(root, "msys2-location.txt"), "utf8").trim(),
        path.join(root, "MSYS2 SDK"),
      );
      const layout = path.join(
        root,
        "native",
        fs.readdirSync(path.join(root, "native"))[0],
      );
      const config = JSON.parse(
        fs
          .readFileSync(path.join(layout, "installer-config.json"), "utf8")
          .replace(/^\uFEFF/, ""),
      );
      const resources = Object.values(config.bundle.resources);
      for (const resource of [
        "soluna-host.dll",
        "soluna-stream.dll",
        "resources/host/assets/desktop.png",
        "resources/host-tools/installer-firewall.ps1",
      ])
        assert.ok(resources.includes(resource), resource);
      assert.ok(resources.every((resource) => !resource.endsWith(".exe")));
      const argumentsUsed = fs.readFileSync(
        path.join(root, "src-tauri", "bundle-args.txt"),
        "utf8",
      );
      assert.match(argumentsUsed, /--features embedded-sunshine/);
      assert.match(argumentsUsed, /--target x86_64-pc-windows-gnu/);
      fs.writeFileSync(
        embedded,
        fixture +
          'New-Item -ItemType File -Path "$OutputDirectory\\resources\\host\\sunshine.exe" | Out-Null\n',
      );
      const rejected = run();
      assert.notEqual(rejected.status, 0);
      assert.match(rejected.stderr, /never standalone engines/);
      assert.equal(
        fs.readFileSync(
          path.join(root, "src-tauri", "bundle-args.txt"),
          "utf8",
        ),
        argumentsUsed,
      );
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);
