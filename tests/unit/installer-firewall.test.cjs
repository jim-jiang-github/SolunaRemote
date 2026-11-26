const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

test(
  "installer records only verified firewall setup and removes its marker on uninstall",
  { skip: process.platform !== "win32" },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "soluna installer "));
    try {
      const tools = path.join(root, "resources", "host-tools");
      fs.mkdirSync(tools, { recursive: true });
      const installer = path.join(tools, "installer-firewall.ps1");
      fs.copyFileSync(path.resolve("app/installer-firewall.ps1"), installer);
      const marker = path.join(tools, "firewall-installed.json");
      const trace = path.join(root, "trace.txt");
      for (const library of ["soluna-host.dll", "soluna-stream.dll"])
        fs.writeFileSync(path.join(root, library), "");
      const quote = (value) => value.replaceAll("'", "''");
      const configure = (failure = false) =>
        fs.writeFileSync(
          path.join(tools, "host-firewall.ps1"),
          `param($Executable, $AppExecutable, [switch]$Remove)\nAdd-Content -LiteralPath '${quote(trace)}' "configure:$Remove"\nexit ${failure ? 1 : 0}\n`,
        );
      const verify = (failure = false) =>
        fs.writeFileSync(
          path.join(tools, "host-firewall-check.ps1"),
          `param($Executable, $AppExecutable)\nAdd-Content -LiteralPath '${quote(trace)}' 'verify'\nexit ${failure ? 4 : 0}\n`,
        );
      const run = (uninstall = false) =>
        spawnSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            installer,
            "-InstallDirectory",
            root,
            ...(uninstall ? ["-Uninstall"] : []),
          ],
          { encoding: "utf8", timeout: 30000 },
        );
      configure();
      verify();
      const installed = run();
      assert.ifError(installed.error);
      assert.equal(installed.status, 0, installed.stderr);
      const record = JSON.parse(
        fs.readFileSync(marker, "utf8").replace(/^\uFEFF/, ""),
      );
      assert.equal(record.app, path.join(root, "solunaremote.exe"));
      assert.equal(record.host, path.join(root, "solunaremote.exe"));
      assert.deepEqual(fs.readFileSync(trace, "utf8").trim().split(/\r?\n/), [
        "configure:False",
        "verify",
      ]);
      verify(true);
      assert.notEqual(run().status, 0);
      assert.equal(fs.existsSync(marker), false);
      verify();
      assert.equal(run().status, 0);
      configure(true);
      assert.notEqual(run(true).status, 0);
      assert.equal(fs.existsSync(marker), true);
      configure();
      assert.equal(run(true).status, 0);
      assert.equal(fs.existsSync(marker), false);
      assert.equal(
        fs.readFileSync(trace, "utf8").trim().split(/\r?\n/).at(-1),
        "configure:True",
      );
      configure(true);
      assert.notEqual(run().status, 0);
      assert.equal(fs.existsSync(marker), false);
      configure();
      fs.unlinkSync(path.join(root, "soluna-host.dll"));
      const missingEngine = run();
      assert.notEqual(missingEngine.status, 0);
      assert.match(missingEngine.stderr, /Missing embedded engine/);
      assert.equal(fs.existsSync(marker), false);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);
