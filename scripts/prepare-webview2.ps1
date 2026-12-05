$ErrorActionPreference = 'Stop'
$directory = Join-Path $PSScriptRoot '../src-tauri/windows'
$destination = Join-Path $directory 'WebView2Bootstrapper.exe'
$expectedHash = '10FD2720374297D03886C70BB3EF26DCDF985D55B30EF885DA05233037FA0375'
$url = 'https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/7f8d8b9e-ec50-49d5-8c71-dd24b007cb3e/MicrosoftEdgeWebview2Setup.exe'
$temporary = Join-Path $directory ([Guid]::NewGuid().ToString() + '.exe')

try {
    $inputFile = $destination
    if (!(Test-Path -LiteralPath $destination)) {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        Invoke-WebRequest -UseBasicParsing -Uri $url -MaximumRedirection 0 -TimeoutSec 60 -OutFile $temporary
        $inputFile = $temporary
    }
    if ((Get-FileHash -LiteralPath $inputFile -Algorithm SHA256).Hash -ne $expectedHash) {
        throw 'Unexpected WebView2 bootstrapper hash. Review the pinned Microsoft artifact.'
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $inputFile
    if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode' -or
        $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -ne 'Microsoft Corporation' -or
        $signature.SignerCertificate.Issuer -notmatch '^CN=Microsoft Code Signing PCA') {
        throw 'WebView2 bootstrapper does not have the expected trusted Microsoft signature.'
    }
    if ($inputFile -eq $temporary) {
        Move-Item -LiteralPath $temporary -Destination $destination -ErrorAction Stop
    }
} finally {
    if (Test-Path -LiteralPath $temporary) {
        Remove-Item -LiteralPath $temporary
    }
}
