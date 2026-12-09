# Security

Kanata GUI sets up access to every keyboard of a computer (a polkit helper that changes group membership, a udev rule, a program that runs kanata) and bundles a build of kanata, so a flaw in it can expose what the user types. Please report one privately.

## Reporting a vulnerability

Use GitHub's [private vulnerability reporting](https://github.com/marcosfariasdevops/kanata-gui/security/advisories/new) (the repository's Security tab, "Report a vulnerability"). Do not open a public issue or pull request for it.

Say what an attacker can do, on which version and package, and how to reproduce it. The fix and the advisory are published together, and you are credited unless you ask not to be. Expect an answer within a week; this is a one-person project, so a fix takes as long as its size asks for, and the advisory says when one is out.

These are in scope:
- the setup helper `kanata-gui-setup`, its polkit action `dev.marcosfarias.KanataGui.setup` and the udev rule and the `uinput` group the packages install ([ADR 0014](docs/adr/0014-privileged-setup.md)): anything that lets a user or a process change group membership, for themselves or another user, without the administrator's password prompt, or that makes the helper do more than `add` and `remove` of the caller;
- `kanata-gui-ctl` and the revert timer ([ADR 0012](docs/adr/0012-revert-outlives-the-app.md)): a way to make them run or restore a config the user did not choose, or to keep a revert from happening;
- the bundled kanata build ([ADR 0015](docs/adr/0015-packaging.md)): a package that ships a kanata other than the pinned, unmodified source, or one with `cmd` enabled;
- the release: a package or a `SHA256SUMS` that does not match what the pipeline built, or a weakness in how the release is signed;
- the app writing a config or a unit that runs something the user did not ask for.

A flaw in kanata itself (its parser, its key handling, its TCP server) goes to the [kanata project](https://github.com/jtroo/kanata/security).

## Supported versions

The project is before 1.0. Only the latest release gets security fixes.

## Verifying a release

Each release attaches `SHA256SUMS`, its signature `SHA256SUMS.sig` and the public key `minisign.pub` (the same key is committed in the repository, in the release directory of `packaging/`). Take the key from the repository, not only from the release, then check the signature and the files:

```sh
minisign -Vm SHA256SUMS -x SHA256SUMS.sig -p minisign.pub
sha256sum --ignore-missing -c SHA256SUMS
```

Install a package only when both pass.
