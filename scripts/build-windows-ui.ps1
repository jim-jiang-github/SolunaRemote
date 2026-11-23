$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()

$root = Split-Path $PSScriptRoot -Parent
$buildScript = Join-Path $PSScriptRoot 'build-windows-local.ps1'
$form = New-Object System.Windows.Forms.Form
$form.Text = 'SolunaRemote Windows 构建'
$form.ClientSize = New-Object System.Drawing.Size(620, 390)
$form.StartPosition = 'CenterScreen'
$form.FormBorderStyle = 'FixedDialog'
$form.MaximizeBox = $false
$form.Font = New-Object System.Drawing.Font('Microsoft YaHei UI', 9)

$title = New-Object System.Windows.Forms.Label
$title.Text = '选择要构建的内容'
$title.SetBounds(20, 15, 560, 28)
$form.Controls.Add($title)

$installer = New-Object System.Windows.Forms.RadioButton
$installer.Text = 'EXE 安装程序（官方预编译 Sunshine）'
$installer.SetBounds(24, 50, 550, 28)
$installer.Checked = $true
$form.Controls.Add($installer)

$embedded = New-Object System.Windows.Forms.RadioButton
$embedded.Text = 'EXE 实验版（编译 Sunshine，核心为独立 DLL）'
$embedded.SetBounds(24, 82, 550, 28)
$form.Controls.Add($embedded)

$preview = New-Object System.Windows.Forms.RadioButton
$preview.Text = 'MSIX 预览包（官方预编译 Sunshine，不可提交商店）'
$preview.SetBounds(24, 114, 570, 28)
$form.Controls.Add($preview)

$store = New-Object System.Windows.Forms.RadioButton
$store.Text = 'MSIX 商店包（官方预编译 Sunshine，未签名）'
$store.SetBounds(24, 146, 570, 28)
$form.Controls.Add($store)

$versionLabel = New-Object System.Windows.Forms.Label
$versionLabel.Text = '商店包版本：'
$versionLabel.SetBounds(24, 188, 100, 25)
$form.Controls.Add($versionLabel)
$version = New-Object System.Windows.Forms.TextBox
$version.SetBounds(130, 185, 140, 27)
$version.Text = '1.0.3.0'
$form.Controls.Add($version)
$version.Enabled = $false
$store.Add_CheckedChanged({ $version.Enabled = $store.Checked })

$help = New-Object System.Windows.Forms.Label
$help.Text = "商店版本需高于已发布版本，格式为 1.0.3.0。`r`n构建不会自动上传商店；结果路径会显示在构建窗口中。"
$help.SetBounds(24, 225, 570, 55)
$form.Controls.Add($help)

$build = New-Object System.Windows.Forms.Button
$build.Text = '开始构建'
$build.SetBounds(380, 320, 100, 35)
$form.Controls.Add($build)
$cancel = New-Object System.Windows.Forms.Button
$cancel.Text = '取消'
$cancel.SetBounds(490, 320, 100, 35)
$cancel.Add_Click({ $form.Close() })
$form.Controls.Add($cancel)
$form.AcceptButton = $build
$form.CancelButton = $cancel

$build.Add_Click({
    if ($installer.Checked) { $mode = 'installer' }
    elseif ($embedded.Checked) { $mode = 'embedded' }
    elseif ($preview.Checked) { $mode = 'preview' }
    else { $mode = 'store' }

    $storeVersion = $version.Text.Trim()
    if ($mode -eq 'store' -and $storeVersion -notmatch '^[0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5}\.0$') {
        [System.Windows.Forms.MessageBox]::Show('请输入四段商店版本，最后一段必须为 0。', '版本无效') | Out-Null
        return
    }

    $message = "构建会更新项目的构建目录。EXE 安装程序和 MSIX 构建还会重新生成 src-tauri\resources，并可能覆盖已有构建产物。`r`n`r`n请先备份这些目录中的个人文件。继续吗？"
    $answer = [System.Windows.Forms.MessageBox]::Show(
        $message, '确认构建', [System.Windows.Forms.MessageBoxButtons]::YesNo,
        [System.Windows.Forms.MessageBoxIcon]::Warning
    )
    if ($answer -ne [System.Windows.Forms.DialogResult]::Yes) { return }

    $arguments = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$buildScript`"", '-Mode', $mode)
    if ($mode -eq 'store') { $arguments += @('-Version', $storeVersion) }
    try {
        Start-Process -FilePath 'powershell.exe' -WorkingDirectory $root -ArgumentList $arguments -ErrorAction Stop | Out-Null
        $form.Close()
    } catch {
        [System.Windows.Forms.MessageBox]::Show("无法启动构建窗口：$($_.Exception.Message)", '启动失败') | Out-Null
    }
})

[void]$form.ShowDialog()
