# Removes LidPush Windows Explorer context menu entries for the current user.
$shellKeys = @(
    "HKCU:\Software\Classes\Directory\shell\LidPush.Scan",
    "HKCU:\Software\Classes\Directory\Background\shell\LidPush.Scan",
    "HKCU:\Software\Classes\*\shell\LidPush.Scan"
)

foreach ($key in $shellKeys) {
    if (Test-Path -LiteralPath $key) {
        Remove-Item -LiteralPath $key -Recurse -Force
    }
}
