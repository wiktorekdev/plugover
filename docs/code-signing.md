# Code signing policy

**Status:** Plugover's Windows builds are not signed yet. We are applying to the
[SignPath Foundation](https://signpath.org/), which signs open-source software for free. This page
says how signing will work once the project is accepted, and the
[releases page](https://github.com/wiktorekdev/plugover/releases) will say which releases are signed.

> Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
> [SignPath Foundation](https://signpath.org/)

The line above applies to signed releases only. Their publisher shows as **SignPath Foundation**.

## What gets signed

Only the Windows program of Plugover itself, built from the source code in
[its repository](https://github.com/wiktorekdev/plugover) by GitHub Actions. Nothing built on
someone's own computer is signed.

Setup also downloads [usbipd-win](https://github.com/dorssel/usbipd-win) or
[usbip-win2](https://github.com/vadimgrn/usbip-win2) from their own releases and checks them
against a checksum fixed in Plugover. They are separate projects, and Plugover does not sign them.

## How a release is made

1. A version tag starts the
   [release workflow](https://github.com/wiktorekdev/plugover/blob/main/.github/workflows/release.yml),
   which builds every file from that tag.
2. An approver checks the build and approves the signing request by hand, for every release.
3. The files are published on the releases page with their checksums and a build attestation.

`plugover update` also checks Plugover's own signature on the checksums before it installs
anything, on Windows and Linux ([Security](security.md)).

## Team

| Role | Who |
|---|---|
| Committers and reviewers | [wiktorekdev](https://github.com/wiktorekdev) |
| Approvers | [wiktorekdev](https://github.com/wiktorekdev) |

A reviewer checks every change from anyone else before it is merged. Everyone on the team uses
two-factor authentication for GitHub and SignPath.

## Privacy

This program will not transfer any information to other networked systems unless specifically
requested by the user or the person installing or operating it, with one exception: the host asks
GitHub twice a day whether a new version is out, which you can turn off from version
0.14. See the [privacy policy](privacy.md).

## What it changes on your computer

Setup shows what it will do and changes nothing until you agree. [Files and services](files.md)
lists everything it adds, and `plugover setup --uninstall` [removes it](install.md#removing).

## Reporting a problem

If a signed file looks wrong or does something this page rules out, report it privately on the
[Security tab](https://github.com/wiktorekdev/plugover/security).
