const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

test(
  "NSIS upgrades reuse the registered directory and skip maintenance and directory pages",
  { skip: process.platform !== "win32", timeout: 90000 },
  (t) => {
    const nsis = path.join(process.env.LOCALAPPDATA, "tauri", "NSIS");
    const compiler = path.join(nsis, "makensis.exe");
    if (!fs.existsSync(compiler)) {
      t.skip("Bundle the Windows installer to prepare NSIS first");
      return;
    }
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "soluna-upgrade-"));
    const registryKey = `Software\\SolunaRemoteInstallerTests\\${path.basename(root)}`;
    const source = fs.readFileSync("src-tauri/windows/installer.nsi", "utf8");
    const functions = [
      "FindWixInstall",
      "PageReinstall",
      "PageLeaveReinstall",
      "PageReinstallUpdateSelection",
    ]
      .map((name) => {
        const match = source.match(
          new RegExp(`Function ${name}\\r?\\n[\\s\\S]*?\\r?\\nFunctionEnd`),
        );
        assert.ok(
          match,
          `${name} must be included from the production template`,
        );
        return match[0];
      })
      .join("\n");
    const languages = [...functions.matchAll(/\$\(([^)]+)\)/g)]
      .map((match) => match[1])
      .filter((name) => !name.startsWith("^"));
    const quote = (value) =>
      value.replaceAll("$", () => "$$").replaceAll('"', '$\\"');
    const harness = `
Unicode true
RequestExecutionLevel user
!include MUI2.nsh
!include FileFunc.nsh
!include StrFunc.nsh
\${StrCase}
\${StrLoc}
\${StrRep}
!addplugindir "${quote(path.join(nsis, "Plugins", "x86-unicode", "additional"))}"
!include "${quote(path.resolve("src-tauri/windows/installer-hooks.nsh"))}"
!define PRODUCTNAME "SolunaInstallerTest-${path.basename(root)}"
!define MANUFACTURER "SolunaInstallerTest"
!define VERSION "0.4.0"
!define MAINBINARYNAME "test-app"
!define MANUPRODUCTKEY "${registryKey}\\Install"
!define UNINSTKEY "${registryKey}\\Uninstall"
!define ALLOWDOWNGRADES "true"
Name "\${PRODUCTNAME}"
OutFile "${quote(path.join(root, "setup.exe"))}"
InstallDir "$EXEDIR\\fresh"
Var PassiveMode
Var UpdateMode
Var WixMode
Var ReinstallPageCheck
!define MUI_PAGE_CUSTOMFUNCTION_SHOW SolunaWelcomeShow
!insertmacro MUI_PAGE_WELCOME
Page custom PageReinstall PageLeaveReinstall
!define MUI_PAGE_CUSTOMFUNCTION_PRE SolunaSkipDirectory
!define MUI_PAGE_CUSTOMFUNCTION_SHOW RecordDirectory
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_NOAUTOCLOSE
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "English"
${[...new Set(languages)].map((name) => `LangString ${name} \${LANG_ENGLISH} "${name}"`).join("\n")}
!insertmacro SOLUNA_INSTALLER_UPGRADE_FUNCTIONS
${functions}
Function .onInit
  SetShellVarContext current
  SetRegView 64
  DeleteRegKey HKCU "${registryKey}"
  ReadINIStr $0 "$EXEDIR\\case.ini" "case" "version"
  \${If} $0 != ""
    WriteRegStr SHCTX "\${UNINSTKEY}" "DisplayVersion" $0
    WriteRegStr SHCTX "\${UNINSTKEY}" "UninstallString" '"$EXEDIR\\previous\\uninstall.exe"'
    ReadINIStr $0 "$EXEDIR\\case.ini" "case" "fallback"
    \${If} $0 = 1
      WriteRegStr SHCTX "\${UNINSTKEY}" "InstallLocation" '"$EXEDIR\\previous"'
    \${Else}
      WriteRegStr SHCTX "\${MANUPRODUCTKEY}" "" "$EXEDIR\\previous"
    \${EndIf}
  \${EndIf}
  Call SolunaDetectUpgrade
FunctionEnd
Function RecordDirectory
  FileOpen $0 "$EXEDIR\\directory-shown" w
  FileClose $0
FunctionEnd
Function .onGUIEnd
  DeleteRegKey HKCU "${registryKey}"
FunctionEnd
Section
  SetOutPath "$INSTDIR"
  FileOpen $0 "$INSTDIR\\test-app.exe" w
  FileWrite $0 "updated"
  FileClose $0
  FileOpen $0 "$EXEDIR\\result.txt" w
  FileWrite $0 "$SolunaUpgrade$\\r$\\n$INSTDIR"
  FileClose $0
SectionEnd
`;
    const driver = `
param([string]$Setup, [string]$Result, [switch]$Upgrade, [switch]$Maintenance)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class InstallerUi {
 [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr parent, int id);
 [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hwnd, uint message, IntPtr w, IntPtr l);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int length);
}
'@
$p = Start-Process -FilePath $Setup -PassThru
function ClickNext {
  $button = [InstallerUi]::GetDlgItem($p.MainWindowHandle, 1)
  if ($button -eq [IntPtr]::Zero -or -not [InstallerUi]::IsWindowEnabled($button) -or -not [InstallerUi]::IsWindowVisible($button)) { throw 'Expected an enabled visible Next button' }
  $null = [InstallerUi]::SendMessage($button, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero)
}
try {
  $deadline = [DateTime]::UtcNow.AddSeconds(10)
  do { $p.Refresh(); if ($p.HasExited) { throw 'Installer exited before welcome' }; Start-Sleep -Milliseconds 50 } while ($p.MainWindowHandle -eq 0 -and [DateTime]::UtcNow -lt $deadline)
  if ($p.MainWindowHandle -eq 0) { throw 'No installer window' }
  Start-Sleep -Milliseconds 200
  ClickNext
  $directory = Join-Path (Split-Path $Result) 'directory-shown'
  if ($Maintenance) {
    Start-Sleep -Milliseconds 300
    if ((Test-Path $Result) -or (Test-Path $directory)) { throw 'A newer installed version must retain maintenance confirmation' }
    return
  }
  $deadline = [DateTime]::UtcNow.AddSeconds(10)
  do {
    if (-not $Upgrade -and (Test-Path $directory)) { break }
    if (Test-Path $Result) { break }
    Start-Sleep -Milliseconds 50
  } while ([DateTime]::UtcNow -lt $deadline)
  if ($Upgrade) {
    if (Test-Path $directory) { throw 'Upgrade displayed the directory page' }
    if (-not (Test-Path $Result)) { throw 'Next did not begin the upgrade' }
  } else {
    if (-not (Test-Path $directory)) { throw 'First install must display the directory page' }
    if (Test-Path $Result) { throw 'Installation began before directory confirmation' }
    ClickNext
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while (-not (Test-Path $Result) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 50 }
    if (-not (Test-Path $Result)) { throw 'Install did not finish' }
  }
} finally {
  if (-not $p.HasExited) {
    $null = [InstallerUi]::SendMessage($p.MainWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(1000)) { Stop-Process -Id $p.Id }
  }
}
`;
    try {
      fs.writeFileSync(path.join(root, "installer.nsi"), harness);
      fs.writeFileSync(path.join(root, "drive.ps1"), driver);
      const compile = spawnSync(
        compiler,
        ["/V2", path.join(root, "installer.nsi")],
        {
          encoding: "utf8",
          timeout: 30000,
        },
      );
      assert.equal(compile.status, 0, compile.stdout + compile.stderr);
      fs.mkdirSync(path.join(root, "previous"));
      for (const scenario of [
        { name: "first install", version: "", upgrade: false },
        { name: "same version", version: "0.4.0", upgrade: true },
        { name: "older version", version: "0.3.0", upgrade: true },
        {
          name: "InstallLocation fallback",
          version: "0.4.0",
          fallback: true,
          upgrade: true,
        },
        { name: "newer version", version: "0.5.0", maintenance: true },
        {
          name: "stale registry without executable",
          version: "0.3.0",
          missing: true,
          maintenance: true,
        },
      ]) {
        const executable = path.join(root, "previous", "test-app.exe");
        fs.writeFileSync(executable, "previous");
        if (scenario.missing) fs.unlinkSync(executable);
        for (const file of ["result.txt", "directory-shown"])
          fs.rmSync(path.join(root, file), { force: true });
        fs.writeFileSync(
          path.join(root, "case.ini"),
          `[case]\r\nversion=${scenario.version}\r\nfallback=${scenario.fallback ? 1 : 0}\r\n`,
        );
        const result = spawnSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            path.join(root, "drive.ps1"),
            "-Setup",
            path.join(root, "setup.exe"),
            "-Result",
            path.join(root, "result.txt"),
            ...(scenario.upgrade ? ["-Upgrade"] : []),
            ...(scenario.maintenance ? ["-Maintenance"] : []),
          ],
          { encoding: "utf8", timeout: 20000 },
        );
        assert.equal(
          result.status,
          0,
          `${scenario.name}: ${result.stdout}${result.stderr}`,
        );
        if (!scenario.maintenance) {
          const [upgrade, directory] = fs
            .readFileSync(path.join(root, "result.txt"), "utf8")
            .split(/\r?\n/);
          assert.equal(upgrade, scenario.upgrade ? "1" : "0", scenario.name);
          assert.equal(
            directory,
            path.join(root, scenario.upgrade ? "previous" : "fresh"),
            scenario.name,
          );
          assert.equal(
            fs.readFileSync(path.join(directory, "test-app.exe"), "utf8"),
            "updated",
          );
        }
      }
    } finally {
      spawnSync(
        "powershell.exe",
        [
          "-NoProfile",
          "-Command",
          `Remove-Item -LiteralPath 'HKCU:\\${registryKey}' -Recurse -Force -ErrorAction SilentlyContinue`,
        ],
        { encoding: "utf8" },
      );
      fs.rmSync(root, {
        recursive: true,
        force: true,
        maxRetries: 5,
        retryDelay: 200,
      });
    }
  },
);
