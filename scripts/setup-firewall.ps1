# Run once in an elevated (Administrator) PowerShell to allow PCBridge on Private Wi-Fi networks.
param(
    [int]$Port = 7878
)

$RuleName = "PCBridge"
Get-NetFirewallRule -DisplayName $RuleName -ErrorAction SilentlyContinue | Remove-NetFirewallRule
New-NetFirewallRule `
    -DisplayName $RuleName `
    -Direction Inbound `
    -Protocol TCP `
    -LocalPort $Port `
    -Profile Private `
    -Action Allow | Out-Null

Write-Host "Firewall rule '$RuleName' added for TCP port $Port (Private networks)."
