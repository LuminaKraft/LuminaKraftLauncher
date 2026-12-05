param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
if (!$env:WINDOWS_RELEASE_SIGNER) { throw 'Expected Windows publisher is missing' }
$file = (Resolve-Path -LiteralPath $Path).Path
$signature = Get-AuthenticodeSignature -LiteralPath $file
if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode' -or
    !$signature.TimeStamperCertificate -or $signature.SignerCertificate.Subject -cne $env:WINDOWS_RELEASE_SIGNER) {
    throw "Invalid Authenticode publisher or timestamp for $file"
}
$sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
$signtool = Get-ChildItem (Join-Path $sdk '*/x64/signtool.exe') |
    Sort-Object { [Version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (!$signtool) { throw 'Windows SDK SignTool is unavailable' }
& $signtool.FullName verify /pa /all /tw /v $file
if ($LASTEXITCODE) { throw 'Windows SDK signature verification failed' }
