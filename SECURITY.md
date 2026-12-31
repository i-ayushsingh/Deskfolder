# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `0.3.x` | Yes |
| `0.2.x` | No (upgrade to `0.3.0`) |
| `0.1.x` | No |

## Supported Platform

- **Windows 11 x64** (primary target, build `22000+`)
- **Windows 10 x64** (best-effort; WebView2 Runtime `>= 110.0.1531.0` required)

## Updates & Integrity

DeskFolder does not include an automatic updater. Download updates manually from [GitHub Releases](https://github.com/i-ayushsingh/Deskfolder/releases). Production installers are currently unsigned — verify downloaded files against `SHA256SUMS.txt` on the release page before running.

## Reporting a Vulnerability

Please **do not** open a public issue for security vulnerabilities.

Instead, contact the maintainer privately via the repository's [GitHub profile](https://github.com/i-ayushsingh) or GitHub's security advisory flow if enabled on the repository.

Please include:
- A concise description of the issue and its impact.
- Minimal reproduction steps or proof of concept.
- Any suggested fix (optional).
