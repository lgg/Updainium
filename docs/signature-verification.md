# Native signature verification (development)

SHA-256 integrity and publisher trust are separate. The details view can explicitly verify the exact cached release asset; the report is session-local and bound to source, release, cache path and SHA-256. A changed asset or cache identity invalidates the displayed report. Ordinary installer launch repeats native verification in the backend; confirmed invalid evidence blocks launch, including the installer-location fallback. Missing or unsupported signatures are not represented as trusted and do not by themselves prohibit a manual interactive installation. Native policy (including Gatekeeper) is never bypassed.

| Platform | Supported artifact evidence | Limits |
| --- | --- | --- |
| Windows | Authenticode for supported executable/installer formats using the native PowerShell security cmdlet and local certificate policy | Unknown errors or untrusted certificates are not proof of validity; archives do not establish executable signer trust |
| macOS | codesign verification and separate Gatekeeper assessment for supported code objects and DMG files | Signed archives are not inferred from inner contents; managed .app verification remains independent; PKG signature inspection still pending |
| Linux | RPM native signature and digest checks against the existing local RPM key database | No automatic key import; no inferred signer trust for DEB, detached signatures, archives or AppImage |

Verification uses bounded subprocesses and read-only native tools. The report is not an unattended-update authorization. Installed-app review and detached signature trust configuration still require implementation and native acceptance. No platform build has been verified by this code change.

Installed signature review is explicit and read-only. It resolves a unique tracked catalog ID and its managed executable or exact native Windows registered executable/macOS application bundle. It reports the inspected version and scope, not the integrity of an entire Windows installation. Linux installed executable and package-database publisher signatures are unsupported; signed downloaded RPM artifacts remain independently verifiable. Reports are observations, not ongoing monitoring or authorization.
