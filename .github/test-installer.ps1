# Installs Kitesurf from dist\ by clicking through its windows, updates it while it's running, and uninstalls it.
# For GitHub only: on your own PC it would replace and then remove the Kitesurf you use, with its settings.
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'This would remove the Kitesurf on this PC. It is meant for GitHub.' }

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type -Namespace Win32 -Name User32 -MemberDefinition '[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);'

function Assert($condition, $message) {
    if (-not $condition) { throw "Failed: $message" }
    Write-Host "ok: $message"
}

function Wait-Until($seconds, [scriptblock] $condition) {
    for ($i = 0; $i -lt $seconds * 5; $i++) {
        $found = & $condition
        if ($found) { return $found }
        Start-Sleep -Milliseconds 200
    }
}

function Save-Screen($name) {
    New-Item -ItemType Directory -Force target\screen | Out-Null
    $size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = [System.Drawing.Bitmap]::new($size.Width, $size.Height)
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
    $picture.Save((Join-Path $PWD "target\screen\$name.png"))
}

$automation = [System.Windows.Automation.AutomationElement]
$children = [System.Windows.Automation.TreeScope]::Children
$descendants = [System.Windows.Automation.TreeScope]::Descendants

function Find-Setup {
    foreach ($window in $automation::RootElement.FindAll($children, [System.Windows.Automation.Condition]::TrueCondition)) {
        if ($window.Current.ClassName -eq 'TWizardForm') { return $window }
    }
}

function Find-Button($name) {
    $setup = Find-Setup
    if (-not $setup) { return }
    foreach ($control in $setup.FindAll($descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
        if ($control.Current.ClassName -eq 'TNewButton' -and $control.Current.Name.Replace('&', '') -eq $name -and $control.Current.IsEnabled) {
            return $control
        }
    }
}

function Press($name) {
    $button = Wait-Until 60 { Find-Button $name }
    Assert $button "there's a button named $name"
    Start-Sleep -Milliseconds 700
    Save-Screen "installer-$name"
    # BM_CLICK. Buttons in a dark installer don't offer UI Automation's own way to press them.
    [Win32.User32]::PostMessageW($button.Current.NativeWindowHandle, 0xF5, 0, 0) | Out-Null
}

$setup = Get-Item dist\KitesurfSetup-*.exe
Assert (@($setup).Count -eq 1) "there's one installer: $($setup.Name)"
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Kitesurf'
$exe = Join-Path $folder 'Kitesurf.exe'
$data = Join-Path $env:APPDATA 'Kitesurf'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
function Get-Startup { (Get-Item $run).GetValue('Kitesurf') }
function Get-Entry { @(Get-ItemProperty "$uninstall\*" | Where-Object DisplayName -eq 'Kitesurf') }

# A fresh Windows doesn't have Microsoft's runtime, and this machine does, so look inside.
$inside = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes((Resolve-Path target\release\kitesurf.exe)))
Assert ($inside -notmatch '(?i)vcruntime140\.dll') 'the app brings all it needs'

# The way people install it.
$wizard = Start-Process $setup -PassThru
Press 'Next'
Press 'Install'
Press 'Finish'
Assert $wizard.WaitForExit(20000) 'the installer closes'
$app = Wait-Until 20 { Get-Process Kitesurf -ErrorAction SilentlyContinue }
Assert $app 'Kitesurf starts at the end'
Start-Sleep 3
Save-Screen 'installed'
Assert (-not $app.HasExited) 'and keeps running'
Assert ($app.Path -eq $exe) 'from its folder'
Assert ((Get-Startup) -eq "`"$exe`" --startup") 'it starts with Windows'
Assert (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Kitesurf.lnk") "it's in the Start menu"
Assert ((Get-Entry).Count -eq 1) "it's in the list of installed apps"

# An update, with Kitesurf open, settings of its own, and starting with Windows turned off.
New-Item -ItemType Directory -Force "$data\logs" | Out-Null
Set-Content "$data\kitesurf.ini" 'box_color = white'
Set-Content "$data\memory.json" '[]'
Set-Content "$data\mine.txt" 'not from Kitesurf'
Remove-ItemProperty $run Kitesurf
$update = Start-Process $setup $quiet -Wait -PassThru
Assert ($update.ExitCode -eq 0) 'an update installs'
Assert $app.HasExited 'it closes the Kitesurf that was open'
Assert ((Get-Content "$data\kitesurf.ini") -eq 'box_color = white') 'it keeps the settings'
Assert (Test-Path "$data\memory.json") 'and the last requests'
Assert (-not (Get-Startup)) 'it leaves starting with Windows off'
Assert ((Get-Entry).Count -eq 1) "it doesn't install a second one"

# The uninstaller copies itself elsewhere and returns early, so wait for the result.
$app = Start-Process $exe '--startup' -PassThru
Start-Sleep 3
Assert (-not $app.HasExited) 'the updated Kitesurf runs'
Start-Process "$folder\unins000.exe" $quiet -Wait
Assert (Wait-Until 30 { -not (Test-Path $folder) }) 'uninstalling removes the app'
Assert $app.HasExited 'after closing it'
Assert (-not (Test-Path "$data\kitesurf.ini") -and -not (Test-Path "$data\logs")) 'its settings and logs are gone'
Assert (-not (Test-Path "$data\memory.json")) 'and so are the last requests'
Assert (Test-Path "$data\mine.txt") "a file that isn't Kitesurf's stays"
Assert (-not (Get-Startup)) 'it no longer starts with Windows'
Assert ((Get-Entry).Count -eq 0) "it's no longer in the list of installed apps"
