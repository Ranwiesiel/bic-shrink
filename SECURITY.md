# Security Policy

## Supported versions

| Version | Supported |
|---|---|
| 1.0.x | Yes |
| < 1.0 | No |

## Reporting a vulnerability

Please report security issues privately through GitHub's private vulnerability reporting / Security Advisories for this repository. Do not open a public issue for a suspected vulnerability.

Include a clear description, affected version, reproduction steps or proof of concept, and the impact you observed. If the issue involves a shipped artifact, include its file name and SHA-256 from `SHA256SUMS`.

## Security model

### No network

The shipped product has no network code. Compression runs locally: `bic-core` is platform-neutral (no subprocess network, no OS threads, no platform branches) and is checked against `wasm32-unknown-unknown` as an enforceable purity gate. The CLI/GUI/shell integrations do not upload files or contact network services.

### Instance lock

The single-instance guard is a cross-process file lock (`BIC_LOCK_PATH`, default under the per-user runtime directory) rather than a Windows named mutex. This is a deliberate 1.0 deviation from the original design: the file lock is portable across Windows and Unix, is released by the OS on process exit, and keeps the documented behavior (a second launch waits up to 120 s, then reports that another job is running; the CLI exits 3). It coordinates concurrent jobs; it is not a security boundary.

### Windows publisher certificate (self-signed)

Windows release artifacts are signed with a self-signed code-signing certificate:

- Subject: `CN=Ronggo`
- SHA-1 thumbprint (pinned): `834A05506F3367EBA20B3096AD9DA5DB6374CA58`

The installer trusts the pinned publisher certificate automatically; it does not prompt. The pinned SHA-1 thumbprint is documented in the README and in `expected-signer.txt`.

If trust is established, `trust-package-signer.ps1` imports the certificate into `LocalMachine\TrustedPeople` only. Before importing it validates that:

- `expected-signer.txt` exists and parses;
- the package has a signer certificate;
- the signer subject equals the expected subject;
- the signer SHA-1 thumbprint equals the expected thumbprint;
- the certificate is self-signed (issuer == subject);
- the EKU contains code signing (`1.3.6.1.5.5.7.3.3`) and nothing else;
- `BasicConstraints` is `CA:false`.

The installer never writes to `Root`, `AuthRoot`, or `CA`. Thumbprint pinning prevents a substituted `.msix` from enrolling a different publisher under the same subject.

**Removing trust.** Running the uninstaller removes the pinned certificate by thumbprint from `LocalMachine\TrustedPeople` and `CurrentUser\TrustedPeople`, removes the sparse package / legacy registry keys, and deletes `HKLM\SOFTWARE\BuiltInCompress`. To remove trust manually, delete the certificate with thumbprint `834A05506F3367EBA20B3096AD9DA5DB6374CA58` from `LocalMachine\TrustedPeople` (and `CurrentUser\TrustedPeople` if present).

**Compromised PFX impact.** A compromised PFX (and its password) would allow an attacker to sign code as `CN=Ronggo`. On machines that trusted this pinned certificate, that signature could make a malicious package or binary appear to come from the same publisher. It does not create trust on machines that never imported the certificate, but affected machines should remove the certificate and treat artifacts signed by that identity as untrusted until a new publisher identity is issued.

### PFX custody

The release PFX and its password are kept outside the repository. They are stored in GitHub Actions secrets (`BIC_PFX_BASE64`, `BIC_PFX_PASSWORD`) and in an offline backup. The committed `integrations/windows/expected-signer.txt` records only the pinned subject and thumbprint, not the private key.

Loss of the PFX breaks in-place upgrades because MSIX upgrades require the same publisher identity. Recovery is to uninstall the old package, remove the old trusted certificate, and install a package signed with the new identity (rotation is a reinstall, not an in-place update).

### Ghostscript tier 2 limitation

PDF tier 2 is optional and runs only when `gs` (Ghostscript) is available. The invocation uses `-dSAFER`, null stdio, private temp files, and a 120 second timeout. There is **no OS job-object sandbox** and no guarantee that Ghostscript itself cannot be exploited by a malicious PDF. This is a documented limitation, not a security boundary. Treat untrusted PDFs accordingly and prefer tier 0/1 when possible.
