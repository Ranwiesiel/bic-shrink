# Offline structural test for the sparse package manifest and GUI package identity.
# Windows PowerShell 5.1 only; no modules, no registry, no package registration.
$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\..\..'))
$manifestPath = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-stamped-manifest-{0}.xml' -f [guid]::NewGuid().ToString('N'))
$releaseAppxPath = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-release-appx-{0}.xml' -f [guid]::NewGuid().ToString('N'))
$releaseIdentityPath = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-release-identity-{0}.manifest' -f [guid]::NewGuid().ToString('N'))

$failures = New-Object 'System.Collections.Generic.List[string]'

function Add-Failure {
    param([string]$Message)
    $script:failures.Add($Message)
}

function Check-Text {
    param([string]$Label, [string]$Actual, [string]$Expected)
    if ($Actual -cne $Expected) {
        Add-Failure "FAIL [$Label]: expected <$Expected>, got <$Actual>"
    }
}

function Get-Attr {
    param([System.Xml.XmlDocument]$Doc, [System.Xml.XmlNamespaceManager]$Ns, [string]$XPath, [string]$Name)
    $node = $Doc.SelectSingleNode($XPath, $Ns)
    if ($null -eq $node) {
        Add-Failure "FAIL [$XPath/@$Name]: node not found"
        return $null
    }
    return $node.GetAttribute($Name)
}

function sparse_capabilities_present {
    param([System.Xml.XmlDocument]$Doc, [System.Xml.XmlNamespaceManager]$Ns)
    $nodes = @($Doc.SelectNodes('/ns:Package/ns:Capabilities/rescap:Capability', $Ns))
    $names = @($nodes | ForEach-Object { $_.GetAttribute('Name') } | Sort-Object)
    $expected = @('runFullTrust', 'unvirtualizedResources')
    if ($names.Count -ne $expected.Count) {
        Add-Failure "FAIL [sparse_capabilities_present]: expected $($expected.Count) rescap capabilities, found $($names.Count)"
        return
    }
    for ($i = 0; $i -lt $expected.Count; $i++) {
        Check-Text "sparse_capabilities_present[$i]" $names[$i] $expected[$i]
    }
}

function Register-Namespaces {
    param([System.Xml.XmlDocument]$Doc)
    $ns = New-Object System.Xml.XmlNamespaceManager($Doc.NameTable)
    $ns.AddNamespace('asm', 'urn:schemas-microsoft-com:asm.v1')
    $ns.AddNamespace('msix', 'urn:schemas-microsoft-com:msix.v1')
    $ns.AddNamespace('ns', 'http://schemas.microsoft.com/appx/manifest/foundation/windows10')
    $ns.AddNamespace('uap', 'http://schemas.microsoft.com/appx/manifest/uap/windows10')
    $ns.AddNamespace('uap10', 'http://schemas.microsoft.com/appx/manifest/uap/windows10/10')
    $ns.AddNamespace('rescap', 'http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities')
    $ns.AddNamespace('com', 'http://schemas.microsoft.com/appx/manifest/com/windows10')
    $ns.AddNamespace('desktop4', 'http://schemas.microsoft.com/appx/manifest/desktop/windows10/4')
    $ns.AddNamespace('desktop5', 'http://schemas.microsoft.com/appx/manifest/desktop/windows10/5')
    # XmlNamespaceManager implements IEnumerable; returning it normally makes
    # PowerShell enumerate its prefixes into an Object[].
    Write-Output -NoEnumerate $ns
}

function Assert-IdentityResource {
    # The GUI embeds a Win32 side-by-side <assembly><msix> resource, NOT the
    # <Package> Appx manifest. Assert the exact shape and all three IDs.
    param([System.Xml.XmlDocument]$Doc, [string]$Label, [string]$Publisher, [string]$PackageName, [string]$ApplicationId)
    $root = $Doc.DocumentElement
    if ($null -eq $root -or $root.LocalName -cne 'assembly' -or $root.NamespaceURI -cne 'urn:schemas-microsoft-com:asm.v1') {
        Add-Failure "FAIL [$Label root]: expected <assembly> in asm.v1, got <$($root.LocalName)> in '$($root.NamespaceURI)'"
        return
    }
    Check-Text "$Label manifestVersion" $root.GetAttribute('manifestVersion') '1.0'
    $ns = Register-Namespaces $Doc
    $msix = $Doc.SelectSingleNode('/asm:assembly/msix:msix', $ns)
    if ($null -eq $msix) {
        Add-Failure "FAIL [$Label msix]: direct <msix> child of <assembly> not found"
        return
    }
    Check-Text "$Label publisher" $msix.GetAttribute('publisher') $Publisher
    Check-Text "$Label packageName" $msix.GetAttribute('packageName') $PackageName
    Check-Text "$Label applicationId" $msix.GetAttribute('applicationId') $ApplicationId
}

function msix_metadata_matches_identity {
    param([System.Xml.XmlDocument]$IdentityDoc, [System.Xml.XmlNamespaceManager]$IdentityNs, [string]$AppManifestPath)
    if (-not (Test-Path -LiteralPath $AppManifestPath -PathType Leaf)) {
        Add-Failure "FAIL [msix_metadata_matches_identity]: app.manifest not found at $AppManifestPath"
        return
    }
    try {
        $appDoc = New-Object System.Xml.XmlDocument
        $appDoc.Load($AppManifestPath)
    } catch {
        Add-Failure "FAIL [msix_metadata_matches_identity]: cannot parse app.manifest: $_"
        return
    }
    $publisher = Get-Attr $IdentityDoc $IdentityNs '/ns:Package/ns:Identity' 'Publisher'
    $packageName = Get-Attr $IdentityDoc $IdentityNs '/ns:Package/ns:Identity' 'Name'
    $applicationId = Get-Attr $IdentityDoc $IdentityNs '/ns:Package/ns:Applications/ns:Application' 'Id'
    Assert-IdentityResource $appDoc 'dev identity resource' $publisher $packageName $applicationId
}

try {
    Push-Location $repoRoot
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
    $global:LASTEXITCODE = 0
    # cargo writes pre-existing workspace warnings to stderr; with EAP=Stop
    # PowerShell would turn them into terminating errors. Read them as text.
    $previousEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $output = (& cargo xtask stamp-manifest --mode dev --out $manifestPath 2>&1 | ForEach-Object { $_.ToString() }) -join "`n"
    $ErrorActionPreference = $previousEap
    if ($LASTEXITCODE -ne 0) {
        Add-Failure "FAIL [stamp-manifest exit code]: $LASTEXITCODE`n$output"
    }
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
        throw "stamp-manifest did not create $manifestPath`n$output"
    }

    $raw = [System.IO.File]::ReadAllText($manifestPath)
    if ($raw.Contains('@')) {
        $token = [regex]::Match($raw, '@[^@]*@').Value
        Add-Failure "FAIL [tokens]: unsubstituted manifest token <$token>"
    }

    $doc = New-Object System.Xml.XmlDocument
    $doc.LoadXml($raw)
    $ns = Register-Namespaces $doc
    Check-Text 'stamped Appx root' $doc.DocumentElement.LocalName 'Package'

    Check-Text 'Identity/@Name' (Get-Attr $doc $ns '/ns:Package/ns:Identity' 'Name') 'BuiltInCompress'
    Check-Text 'Identity/@Publisher' (Get-Attr $doc $ns '/ns:Package/ns:Identity' 'Publisher') 'CN=Ronggo'
    Check-Text 'Identity/@Version' (Get-Attr $doc $ns '/ns:Package/ns:Identity' 'Version') '0.1.0.0'
    Check-Text 'Identity/@ProcessorArchitecture' (Get-Attr $doc $ns '/ns:Package/ns:Identity' 'ProcessorArchitecture') 'neutral'

    Check-Text 'uap10:AllowExternalContent' $doc.SelectSingleNode('/ns:Package/ns:Properties/uap10:AllowExternalContent', $ns).InnerText 'true'
    sparse_capabilities_present $doc $ns

    Check-Text 'Application/@Id' (Get-Attr $doc $ns '/ns:Package/ns:Applications/ns:Application' 'Id') 'BuiltInCompress'
    Check-Text 'Application/@Executable' (Get-Attr $doc $ns '/ns:Package/ns:Applications/ns:Application' 'Executable') 'bic-gui.exe'
    Check-Text 'Application/@uap10:TrustLevel' $doc.SelectSingleNode('/ns:Package/ns:Applications/ns:Application', $ns).GetAttribute('TrustLevel', 'http://schemas.microsoft.com/appx/manifest/uap/windows10/10') 'mediumIL'
    Check-Text 'Application/@uap10:RuntimeBehavior' $doc.SelectSingleNode('/ns:Package/ns:Applications/ns:Application', $ns).GetAttribute('RuntimeBehavior', 'http://schemas.microsoft.com/appx/manifest/uap/windows10/10') 'win32App'
    Check-Text 'VisualElements/@AppListEntry' (Get-Attr $doc $ns '/ns:Package/ns:Applications/ns:Application/uap:VisualElements' 'AppListEntry') 'none'

    # Verified namespace shape (R8): desktop4 extension, desktop5 item/verb.
    $menuXPath = "/ns:Package/ns:Applications/ns:Application/ns:Extensions/desktop4:Extension[@Category='windows.fileExplorerContextMenus']/desktop4:FileExplorerContextMenus/desktop5:ItemType[@Type='*']/desktop5:Verb[@Id='bic.root']"
    Check-Text 'desktop5:Verb/@Clsid' (Get-Attr $doc $ns $menuXPath 'Clsid') 'd6f197f4-302b-4bda-9c9b-bd6300c919d3'

    $comXPath = "/ns:Package/ns:Applications/ns:Application/ns:Extensions/com:Extension[@Category='windows.comServer']/com:ComServer/com:SurrogateServer/com:Class"
    Check-Text 'com:Class/@Id' (Get-Attr $doc $ns $comXPath 'Id') 'd6f197f4-302b-4bda-9c9b-bd6300c919d3'
    Check-Text 'com:Class/@Path' (Get-Attr $doc $ns $comXPath 'Path') 'bic-win-shell-0.1.0-dev1.dll'
    Check-Text 'com:Class/@ThreadingModel' (Get-Attr $doc $ns $comXPath 'ThreadingModel') 'STA'

    $appManifest = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\app.manifest'))
    msix_metadata_matches_identity $doc $ns $appManifest

    # Release gate: stamp BOTH manifests from the same publisher and assert the
    # GUI resource is <assembly><msix> whose IDs match the Appx <Package>.
    $releasePublisher = 'CN=Release Test Publisher'
    $previousEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $releaseAppxOut = (& cargo xtask stamp-manifest --mode release --out $releaseAppxPath --publisher $releasePublisher 2>&1 | ForEach-Object { $_.ToString() }) -join "`n"
    if ($LASTEXITCODE -ne 0) {
        Add-Failure "FAIL [release stamp-manifest exit code]: $LASTEXITCODE`n$releaseAppxOut"
    }
    $releaseIdentityOut = (& cargo xtask stamp-msix-identity --publisher $releasePublisher --out $releaseIdentityPath 2>&1 | ForEach-Object { $_.ToString() }) -join "`n"
    if ($LASTEXITCODE -ne 0) {
        Add-Failure "FAIL [release stamp-msix-identity exit code]: $LASTEXITCODE`n$releaseIdentityOut"
    }
    $ErrorActionPreference = $previousEap

    if (-not (Test-Path -LiteralPath $releaseAppxPath -PathType Leaf)) {
        Add-Failure 'FAIL [release stamp-manifest]: no Appx manifest was written'
    } elseif (-not (Test-Path -LiteralPath $releaseIdentityPath -PathType Leaf)) {
        Add-Failure 'FAIL [release stamp-msix-identity]: no identity resource was written'
    } else {
        $releaseIdentityRaw = [System.IO.File]::ReadAllText($releaseIdentityPath)
        if ($releaseIdentityRaw.Contains('@IDENTITY_')) {
            Add-Failure 'FAIL [release identity resource]: unsubstituted identity token'
        }
        $releaseDoc = New-Object System.Xml.XmlDocument
        $releaseDoc.LoadXml([System.IO.File]::ReadAllText($releaseAppxPath))
        $releaseNs = Register-Namespaces $releaseDoc
        $releaseIdentityDoc = New-Object System.Xml.XmlDocument
        $releaseIdentityDoc.LoadXml($releaseIdentityRaw)
        Check-Text 'release Appx root' $releaseDoc.DocumentElement.LocalName 'Package'
        Check-Text 'release Identity/@Publisher' (Get-Attr $releaseDoc $releaseNs '/ns:Package/ns:Identity' 'Publisher') $releasePublisher
        Assert-IdentityResource $releaseIdentityDoc 'release identity resource' `
            (Get-Attr $releaseDoc $releaseNs '/ns:Package/ns:Identity' 'Publisher') `
            (Get-Attr $releaseDoc $releaseNs '/ns:Package/ns:Identity' 'Name') `
            (Get-Attr $releaseDoc $releaseNs '/ns:Package/ns:Applications/ns:Application' 'Id')
    }

    # The GUI build refuses a <Package> override before embedding it.
    $buildRs = [System.IO.File]::ReadAllText((Join-Path $repoRoot 'crates\bic-gui\build.rs'))
    if ($buildRs.IndexOf('validate_identity_manifest', [System.StringComparison]::Ordinal) -lt 0) {
        Add-Failure 'FAIL [build.rs]: no guard against embedding an Appx manifest'
    }
} catch {
    Add-Failure "FAIL [exception]: $_"
} finally {
    Pop-Location
    foreach ($tempPath in @($manifestPath, $releaseAppxPath, $releaseIdentityPath)) {
        if (Test-Path -LiteralPath $tempPath -PathType Leaf) {
            Remove-Item -LiteralPath $tempPath -Force
        }
    }
}

if ($failures.Count -gt 0) {
    foreach ($failure in $failures) { Write-Host $failure }
    exit 1
}
Write-Host 'PASS: dev and release Appx identities match their <assembly><msix> GUI identity resources'
exit 0
