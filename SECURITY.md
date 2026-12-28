# Security Policy

## Reporting a vulnerability

Please **do not** open a public issue for security vulnerabilities.

Report privately via a **GitHub security advisory** on this repository
(Security → **Report a vulnerability**).

For bugs and non-security questions, use **GitHub Issues**.

We will acknowledge your report, work with you on a fix, and coordinate
disclosure. Please include reproduction steps, affected version/commit, and your
environment (deployment method, browser, desktop or Android app, and whether
voice is involved).

## Security testing and assurance

Veyvox runs continuous automated security testing. None of it replaces a
report from a human researcher, which is why the section above exists.

- **Static analysis.** CodeQL analyses the TypeScript, the Rust and the workflows on every pull request,
  every push to `master`, and weekly.
- **Dependencies.** OSV-Scanner checks both lockfiles against the OSV database on
  the same schedule. GitHub Dependabot raises update pull requests weekly and
  advisory alerts continuously.
- **Secrets.** gitleaks scans the full git history, not just the diff.
- **Configuration and containers.** Trivy checks infrastructure configuration
  and dependency licenses on every change. The amd64 container image is scanned
  on every change and again before every publish, and fixable high or critical
  findings block both.
- **Supply chain.** Every GitHub Action is pinned to a full commit SHA, jobs run
  with minimal permissions, and published images carry a
  software bill of materials and build provenance.

Findings are triaged, not accumulated. Every dismissal carries a written reason.
The full policy, the workflow inventory, and the recorded exceptions
are in
[`docs/systems/security-scanning.md`](docs/systems/security-scanning.md).

Automated scanning has known gaps, and they are worth stating plainly: nothing attacks a
running instance, and there is no fuzzing. Reports about the API, uploads, voice and the
ports of games are especially welcome.

## Supported versions

Veyvox 1.x receives security fixes. Always run the latest release.
