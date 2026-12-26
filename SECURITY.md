# Security policy

## Report a vulnerability

Use GitHub's private reporting: open the **Security** tab of this repository, choose **Report a vulnerability**, or go
straight to <https://github.com/mikepenz/guardian-shield/security/advisories/new>.

Please do not send an e-mail, and do not open a public issue or pull request for a vulnerability. The private report
is the one channel that is watched, and it keeps the details between you and the maintainer until a fix is out.

A good report says what you found, which version or commit it is in, how to reproduce it, and what an attacker gains.
This is a one-person project: I answer as soon as I can, and I will tell you what I decide and when a fix is out.
If you want to be named in the advisory, say so.

## What counts

Guardian Shield runs a service as root, installs a certificate that your Mac trusts for package registry hosts, and
decides what may be installed. These are in scope:

- a way around a check (a refused package version that gets through, a changed file that is not noticed);
- anything that lets another program change what is allowed, which should only be possible for the app, with Touch ID;
- a way to make the service or the network extension do something for a program that is not the app;
- leaking secrets, tokens or private keys that the app reads, and flaws in how the certificate is made or stored;
- a flaw in how a release is built, signed or published (see [docs/releasing.md](docs/releasing.md)).

The [threat model](docs/threat-model.md) says, attacker by attacker, what Guardian Shield defends against and what it
does not. A case that it says it does not defend against is not a vulnerability, but tell me if you think it should
be defended.

## Supported versions

Only the latest release gets fixes. The project is early software (0.0.x).

## Releases

Every release is built, signed and notarized by one public workflow, and carries a signed build attestation. How to
check a download is in [docs/releasing.md](docs/releasing.md#verify-a-release). If a file does not verify, do not
install it, and report it as above.
