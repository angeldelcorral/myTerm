# Security Policy

## Supported versions

myTerm is in early development. Security fixes are applied to the latest `main`
and the most recent release.

## Reporting a vulnerability

**Please do not open a public issue for security problems.**

Report privately by email to **18492286+angeldelcorral@users.noreply.github.com** with:

- A description of the vulnerability and its impact.
- Steps to reproduce, or a proof of concept.
- The affected version or commit.
- Any suggested mitigation.

You will receive an acknowledgement as soon as possible. We will investigate,
keep you informed of progress, and coordinate a fix and disclosure timeline with
you. Please give us reasonable time to release a fix before public disclosure.

## Scope

myTerm runs a shell and interprets terminal escape sequences from arbitrary
programs, so input parsing and PTY handling are security-sensitive. Reports about
the VT parser, PTY handling, configuration parsing, or the GPU/window frontend
are all in scope.

## Out of scope

- Vulnerabilities in third-party dependencies should be reported upstream; we
  still welcome a heads-up so we can bump versions.
- Issues that require an already-compromised local account.
