# Offline structural/behavior test for release-signer trust pinning.
# Windows PowerShell 5.1 only; no modules. Creates an ephemeral cert and removes
# it in finally. Invokes trust-package-signer.ps1 as a child process so script
# exit codes do not terminate this test host.
$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$windowsDir = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..'))
$trustScript = Join-Path $windowsDir 'trust-package-signer.ps1'
$failures = New-Object 'System.Collections.Generic.List[string]'
$tempRoot = $null
$certsToCleanup = New-Object 'System.Collections.Generic.List[object]'

function Add-Failure {
    param([string]$Message)
    $script:failures.Add($Message)
}

function Assert-Contains {
    param([string]$Text, [string]$Expected, [string]$Label)
    if ($Text.IndexOf($Expected, [System.StringComparison]::OrdinalIgnoreCase) -lt 0) {
        Add-Failure "FAIL [$Label]: missing expected substring <$Expected> in output:`n$Text"
    }
}

function Invoke-TrustScript {
    param(
        [string[]]$Arguments
    )
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = (& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $trustScript @Arguments 2>&1 | ForEach-Object { $_.ToString() }) -join "`n"
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prev
    }
    return @{
        Output   = $output
        ExitCode = $code
    }
}

try {
    $tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-trust-signer-test-' + [guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $tempRoot -Force)

    $cert = New-SelfSignedCertificate -Type Custom `
        -Subject 'CN=Ronggo' `
        -KeyUsage DigitalSignature `
        -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}') `
        -CertStoreLocation 'Cert:\CurrentUser\My'
    $certsToCleanup.Add($cert) | Out-Null

    $cerPath = Join-Path $tempRoot 'ronggo.cer'
    Export-Certificate -Cert $cert -FilePath $cerPath | Out-Null

    if (-not (Test-Path -LiteralPath $trustScript -PathType Leaf)) {
        Add-Failure "FAIL [missing]: trust-package-signer.ps1 does not exist at $trustScript"
    } else {
        # Case 1: matching subject and thumbprint -> exit 0.
        $matchingExpected = Join-Path $tempRoot 'expected-signer-match.txt'
        [System.IO.File]::WriteAllText($matchingExpected, ("subject=CN=Ronggo`r`nsha1={0}`r`n" -f $cert.Thumbprint), [System.Text.Encoding]::ASCII)
        $match = Invoke-TrustScript -Arguments @('-CertificatePath', $cerPath, '-ExpectedSignerFile', $matchingExpected, '-Preview')
        if ($match.ExitCode -ne 0) {
            Add-Failure "FAIL [match exit]: expected exit 0, got $($match.ExitCode). Output:`n$($match.Output)"
        }
        Assert-Contains $match.Output 'subject=' 'match output subject'
        Assert-Contains $match.Output 'thumbprint=' 'match output thumbprint'
        Assert-Contains $match.Output 'trusted=yes' 'match output trusted'

        # Case 2: same subject, different thumbprint -> non-zero, message contains 'thumbprint'.
        $mismatchExpected = Join-Path $tempRoot 'expected-signer-mismatch.txt'
        [System.IO.File]::WriteAllText($mismatchExpected, "subject=CN=Ronggo`r`nsha1=0000000000000000000000000000000000000000`r`n", [System.Text.Encoding]::ASCII)
        $mismatch = Invoke-TrustScript -Arguments @('-CertificatePath', $cerPath, '-ExpectedSignerFile', $mismatchExpected, '-Preview')
        if ($mismatch.ExitCode -eq 0) {
            Add-Failure "FAIL [mismatch exit]: expected non-zero, got 0. Output:`n$($mismatch.Output)"
        }
        Assert-Contains $mismatch.Output 'thumbprint' 'mismatch mentions thumbprint'

        # Case 3: expected file missing -> non-zero, message contains 'expected-signer.txt'.
        $missingExpected = Join-Path $tempRoot 'no-such-expected-signer.txt'
        $missing = Invoke-TrustScript -Arguments @('-CertificatePath', $cerPath, '-ExpectedSignerFile', $missingExpected, '-Preview')
        if ($missing.ExitCode -eq 0) {
            Add-Failure "FAIL [missing exit]: expected non-zero, got 0. Output:`n$($missing.Output)"
        }
        Assert-Contains $missing.Output 'expected-signer.txt' 'missing mentions expected-signer.txt'

        # Case 4: code-signing plus a second EKU (serverAuth) -> non-zero, EKU refusal.
        $multiEkuCert = New-SelfSignedCertificate -Type Custom `
            -Subject 'CN=Ronggo' `
            -KeyUsage DigitalSignature `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3,1.3.6.1.5.5.7.3.1', '2.5.29.19={text}') `
            -CertStoreLocation 'Cert:\CurrentUser\My'
        $certsToCleanup.Add($multiEkuCert) | Out-Null
        $multiEkuCerPath = Join-Path $tempRoot 'ronggo-multi-eku.cer'
        Export-Certificate -Cert $multiEkuCert -FilePath $multiEkuCerPath | Out-Null
        $multiEkuExpected = Join-Path $tempRoot 'expected-signer-multi-eku.txt'
        [System.IO.File]::WriteAllText($multiEkuExpected, ("subject=CN=Ronggo`r`nsha1={0}`r`n" -f $multiEkuCert.Thumbprint), [System.Text.Encoding]::ASCII)
        $multiEku = Invoke-TrustScript -Arguments @('-CertificatePath', $multiEkuCerPath, '-ExpectedSignerFile', $multiEkuExpected, '-Preview')
        if ($multiEku.ExitCode -eq 0) {
            Add-Failure "FAIL [multi-eku exit]: expected non-zero, got 0. Output:`n$($multiEku.Output)"
        }
        Assert-Contains $multiEku.Output 'EKU' 'multi-eku mentions EKU'
        Assert-Contains $multiEku.Output 'trusted=no' 'multi-eku not trusted'
    }
} catch {
    Add-Failure "FAIL [exception]: $_"
} finally {
    foreach ($c in $certsToCleanup) {
        if ($null -ne $c) {
            try {
                $certPath = Join-Path 'Cert:\CurrentUser\My' $c.Thumbprint
                if (Test-Path -LiteralPath $certPath) {
                    Remove-Item -LiteralPath $certPath -Force
                }
            } catch {
                Add-Failure "FAIL [cleanup]: could not remove ephemeral cert $($c.Thumbprint): $_"
            }
        }
    }
    if ($tempRoot -and (Test-Path -LiteralPath $tempRoot -PathType Container)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}

if ($failures.Count -gt 0) {
    foreach ($failure in $failures) { Write-Host $failure }
    exit 1
}
Write-Host 'PASS: trust-package-signer.ps1 enforces subject+thumbprint pinning (match, mismatch, missing expected, multi-EKU refusal)'
exit 0
