# Security reporting for the maintained Updainium fork

This policy applies to the releases and source code of [lgg/Updainium](https://github.com/lgg/Updainium). Report suspected vulnerabilities through the repository's [private security advisory form](https://github.com/lgg/Updainium/security/advisories/new), where available. If private reporting is unavailable, contact the maintainer through their [GitHub profile](https://github.com/lgg) to arrange a private channel; do not post exploit details or secrets in a public issue.

Include affected version, OS, reproduction steps, expected behavior, impact, and sanitized logs where appropriate. Never include API tokens, private repository credentials, personal paths or backup secrets. Reports about the original upstream project should go to that project's maintainers.

## Backup privacy

Public and secret GitHub Gists are both accessible to anyone with their URL. A secret Gist is unlisted, not an access-controlled private backup. Use local backups for sensitive data, review export contents before sharing, and keep credentials in the operating-system credential store. Do not rely on obscurity as access control.

## Maintenance

Security fixes are reviewed and tested before distribution. No guaranteed response or remediation timeframe is asserted by this policy.
