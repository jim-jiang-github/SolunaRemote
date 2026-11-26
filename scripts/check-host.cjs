const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { execFileSync } = require("node:child_process");
const { version: appVersion } = require("../package.json");
const root = path.resolve(__dirname, "..", "host", "bin-source");
const release = JSON.parse(
  fs.readFileSync(path.join(root, "release.json"), "utf8"),
);
const source = path.resolve(__dirname, "..", "submodules", "Sunshine");
const sourceRevision = execFileSync(
  "git",
  ["-C", source, "rev-parse", "HEAD"],
  { encoding: "utf8" },
).trim();
if (
  !["submodules/Sunshine", "third-party/Sunshine"].includes(release.source) ||
  release.sourceRevision !== sourceRevision ||
  release.version !== appVersion
)
  throw new Error(
    "Missing or stale source-built Sunshine; run npm run prepare:host.",
  );
const temporary = fs.mkdtempSync(path.join(os.tmpdir(), "lan-host-version-"));
try {
  execFileSync(
    path.join(root, "sunshine.exe"),
    [path.join(temporary, "sunshine.conf"), "--version"],
    {
      cwd: root,
      windowsHide: true,
      encoding: "utf8",
      timeout: 15000,
    },
  );
} finally {
  fs.rmSync(temporary, { recursive: true, force: true });
}
console.log("Integrated Sunshine host bundle verified.");
