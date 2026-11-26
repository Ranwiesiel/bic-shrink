# Offline structural test for the sparse package manifest and GUI package identity.
# Windows PowerShell 5.1 only; no modules, no registry, no package registration.
$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\..\..'))
$manifestPath = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-stamped-manifest-{0}.xml' -f [guid]::NewGuid().ToString('N'))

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
    $appNs = New-Object System.Xml.XmlNamespaceManager($appDoc.NameTable)
    $appNs.AddNamespace('msix', 'urn:schemas-microsoft-com:msix.v1')
    $msix = $appDoc.SelectSingleNode('//msix:msix', $appNs)
    if ($null -eq $msix) {
        Add-Failure 'FAIL [msix_metadata_matches_identity]: <msix> element not found in app.manifest'
        return
    }
    $publisher = Get-Attr $IdentityDoc $IdentityNs '/ns:Package/ns:Identity' 'Publisher'
    $packageName = Get-Attr $IdentityDoc $IdentityNs '/ns:Package/ns:Identity' 'Name'
    $applicationId = Get-Attr $IdentityDoc $IdentityNs '/ns:Package/ns:Applications/ns:Application' 'Id'
    Check-Text 'msix publisher' $msix.GetAttribute('publisher') $publisher
    Check-Text 'msix packageName' $msix.GetAttribute('packageName') $packageName
    Check-Text 'msix applicationId' $msix.GetAttribute('applicationId') $applicationId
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
    $ns = New-Object System.Xml.XmlNamespaceManager($doc.NameTable)
    $ns.AddNamespace('ns', 'http://schemas.microsoft.com/appx/manifest/foundation/windows10')
    $ns.AddNamespace('uap', 'http://schemas.microsoft.com/appx/manifest/uap/windows10')
    $ns.AddNamespace('uap10', 'http://schemas.microsoft.com/appx/manifest/uap/windows10/10')
    $ns.AddNamespace('rescap', 'http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities')
    $ns.AddNamespace('com', 'http://schemas.microsoft.com/appx/manifest/com/windows10')
    $ns.AddNamespace('desktop4', 'http://schemas.microsoft.com/appx/manifest/desktop/windows10/4')
    $ns.AddNamespace('desktop5', 'http://schemas.microsoft.com/appx/manifest/desktop/windows10/5')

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
} catch {
    Add-Failure "FAIL [exception]: $_"
} finally {
    Pop-Location
    if (Test-Path -LiteralPath $manifestPath -PathType Leaf) {
        Remove-Item -LiteralPath $manifestPath -Force
    }
}

if ($failures.Count -gt 0) {
    foreach ($failure in $failures) { Write-Host $failure }
    exit 1
}
Write-Host 'PASS: stamped sparse manifest and app.manifest identity match the specification'
exit 0
