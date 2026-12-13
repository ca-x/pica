param([Parameter(Mandatory)][string]$Executable)

$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Run on a clean GitHub Actions runner only' }
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class PicaWindows {
    delegate bool Callback(IntPtr window, IntPtr state);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr state);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int size);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll", EntryPoint="GetClassLongPtrW")] public static extern IntPtr ClassValue(IntPtr window, int index);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr param, IntPtr data);
    public static IntPtr[] ForProcess(uint id) {
        var result = new List<IntPtr>();
        EnumWindows((window, state) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner == id) {
                var name = new StringBuilder(128);
                GetClassName(window, name, name.Capacity);
                if (name.ToString() == "NshWindow") result.Add(window);
            }
            return true;
        }, IntPtr.Zero);
        return result.ToArray();
    }
}
'@

function Wait-WindowState([bool]$Visible) {
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do {
        if ($app.HasExited) { throw "Pica exited: $($app.ExitCode)" }
        $windows = @([PicaWindows]::ForProcess($app.Id) | Where-Object { [PicaWindows]::IsWindowVisible($_) })
        if (!$Visible -and !$windows.Count) { return }
        if ($Visible -and $windows.Count -eq 1 -and [PicaWindows]::IsWindowEnabled($windows[0]) -and ![PicaWindows]::IsIconic($windows[0])) {
            return $windows[0]
        }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Expected visible=$Visible; visible NSH windows: $windows"
}

$prefs = Join-Path $HOME '.pica/preferences.json'
if (Test-Path $prefs) { throw 'Refusing to overwrite existing preferences' }
New-Item -ItemType Directory -Force (Split-Path $prefs) | Out-Null
try {
    Set-Content $prefs '{"close_action":"Tray"}' -Encoding utf8NoBOM
    $app = Start-Process -FilePath $Executable -PassThru
    $main = Wait-WindowState $true
    if ([PicaWindows]::ClassValue($main, -14) -eq [IntPtr]::Zero) { throw 'Missing Pica window class icon' }
    Write-Host "Pica window $main has an icon"
    $wmSysCommand = 0x0112
    $scClose = 0xF060
    $wmNshTray = 0x8006
    $traySelect = (1 -shl 16) -bor 0x0400
    foreach ($cycle in 1..2) {
        if (![PicaWindows]::PostMessageW($main, $wmSysCommand, $scClose, 0)) { throw 'SC_CLOSE failed' }
        Wait-WindowState $false
        Write-Host "Pica is hidden after SC_CLOSE ($cycle)"
        Start-Sleep -Milliseconds 500
        if ([PicaWindows]::IsWindowVisible($main)) { throw 'Window reappeared before tray click' }
        foreach ($window in [PicaWindows]::ForProcess($app.Id)) {
            [void][PicaWindows]::PostMessageW($window, $wmNshTray, 0, $traySelect)
        }
        if ((Wait-WindowState $true) -ne $main) { throw 'Restored the wrong window' }
        Write-Host "Pica tray hide and NIN_SELECT restore passed ($cycle)"
    }
    if (![PicaWindows]::PostMessageW($main, 0x10, 0, 0)) { throw 'WM_CLOSE failed' }
    if (!$app.WaitForExit(10000) -or $app.ExitCode -ne 0) { throw 'System close failed' }
} finally {
    if ($app -and !$app.HasExited) { $app.Kill(); $app.WaitForExit() }
    Remove-Item $prefs -ErrorAction SilentlyContinue
}
