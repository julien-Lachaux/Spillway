# Releases

[Français](../fr/releases.md)

A release covers Linux and Windows, each on x86_64 and ARM64. It holds `checksums.txt` and
`checksums.txt.minisig`, a [minisign](https://jedisct1.github.io/minisign/) signature of the
checksums, and these files:

| File | Linux x86_64 | Linux ARM64 | Windows x86_64 and ARM64 |
| --- | --- | --- | --- |
| `spillway`, `spillway-project` | yes | yes | yes |
| `spillway-env`, `spillway-orchestrator`, `spillway-log` | yes | yes | no: an environment is a Linux system (WSL included) |
| `spillway-desktop`, the [desktop application](desktop.md#from-a-release) | yes | yes | yes |

A file for Linux x86_64 has no suffix. The others end with their target:
`-aarch64-unknown-linux-gnu`, `-x86_64-pc-windows-msvc.exe` or `-aarch64-pc-windows-msvc.exe`.
`scripts/release/assets.sh` is the list. There is no build for macOS.

`THIRD-PARTY-LICENSES.txt`, one for every system, holds the [licences of the
dependencies](#the-licences-of-the-dependencies).

CI builds the release; **the operator signs it on their workstation**. The secret key and
its passphrase never go to GitHub: not in the repository, not in a secret, not in a job.

| Who | Does |
| --- | --- |
| CI, `release native` (read-only) | builds on each of the four systems, with a pinned toolchain: the desktop application with the view embedded, the binaries for ARM64 Linux and those for Windows; checks them as below. Also runs on a pull request to `main` |
| CI, `dependency-audit` (read-only) | writes `THIRD-PARTY-LICENSES.txt`. Runs on every pull request |
| CI, `release build` (read-only) | checks the tag, builds the Linux x86_64 binaries with a pinned toolchain on Ubuntu 24.04, checks that the binaries answer the version and run with the glibc of Debian 13, writes the `checksums.txt` of all the files |
| CI, `release draft` (can write releases) | creates a **draft** release with those files |
| Operator | checks and signs the draft, then publishes it |

A draft is invisible to `install`, `self-update` and `spillway-project`.

Releases are **immutable** (repository setting): once published, a release keeps its files and its
tag for good. Nothing can be added either, so everything, the signature included, is uploaded to
the draft. Only the title, the notes and the pre-release and latest marks can still change.

## The licences of the dependencies

Most licences, MIT and BSD among them, ask that their text goes with the programs.
`scripts/release/licences.ts` writes them all in one file, from the lock files: the crates linked
into the programs on every target, the Rust standard library, the npm packages of the view and its
fonts. Never edit the file by hand. To read it, with the Rust toolchain and Node 24:

```bash
(cd crates/spillway/ui && npm ci --omit=dev --ignore-scripts)
node scripts/release/licences.ts THIRD-PARTY-LICENSES.txt
```

CI fails when a dependency has no text, or when an npm package of the view is under a licence that the
script does not allow (`.github/deny.toml` is the list for the crates). A package without a text of
its own takes the one of a package of the same repository. If there is none, copy the text of its
authors, from their repository or an earlier version of the package, to
`scripts/release/licences/<package>.txt`.

## Once

The identifier of the desktop application is `dev.spillway.desktop` (`identifier` in
`crates/spillway/src-tauri/tauri.conf.json`), settled on 2026-12-26. Do not change it once a release
is out: Windows keeps the data of the web view under it. The view stores there the language of
the documentation and the folded sidebar: a change would leave a folder behind and lose them.

### 1. The key

On the workstation, with `minisign` 2 or later (`minisign -v`), `git` and `gh` (logged in)
installed:

```bash
mkdir -p ~/.minisign && chmod 700 ~/.minisign
minisign -G -p ~/.minisign/spillway-release.pub -s ~/.minisign/spillway-release.key
```

Give it a passphrase (do not use `-W`, which leaves the key unprotected). Keep a copy of the
secret key and of the passphrase somewhere safe, apart from each other.

minisign 2 makes an SLH-DSA key (post-quantum), whose public half starts with `U0`, and says that
minisign 0.12 and earlier cannot verify its signatures. That is expected: Spillway's binaries
verify them on their own, without the `minisign` command. Only a check by hand needs minisign 2,
which Debian 13 does not have (it ships 0.12): do it on the workstation. An Ed25519 key (`RW`,
`minisign -G -E`) works too, and every version of minisign verifies it.

### 2. The public key on each environment

On each remote environment, as root (`su -`), with the two lines of
`spillway-release.pub`:

```bash
install -d -m 755 /etc/spillway
cat > /etc/spillway/release.pub     # paste the two lines, then Ctrl-D
chmod 644 /etc/spillway/release.pub
```

Until that file exists, `self-update` installs nothing. Only root writes it, so an agent
cannot replace the key.

With that file, [`install`](install.md#the-signature-of-the-release) and `spillway-project`
also refuse a release that this key did not sign. On a workstation or in CI without root,
`spillway-project` takes the same two lines from
[your own configuration folder](spillway-project.md#signature).

### 3. The tags on the forge

In the repository settings, add a tag ruleset for `v*` that restricts creation, update and
deletion to the operator. It is what stops someone else from releasing: the checks of the
workflow live in the tagged commit itself.

The rule applies to you too: add the operator's role ("Repository admin") to the ruleset's **Bypass
list**, always allowed. Otherwise the push of the tag answers "Cannot create ref due to creations
being restricted". Correct the list then, and push the tag again; do not disable the ruleset.

### 4. Immutable releases

In the repository settings, under **Releases**, enable release immutability. It applies to a
release when it is published, not to drafts.

## Each release

1. Set `version` in the root `Cargo.toml` (and `Cargo.lock`), write the release notes in
   `docs/release-notes/vX.Y.Z.md`, known limits included, and bring that commit to `main`. The build
   refuses a tag that the binaries do not answer, or that has no notes.
2. Tag the commit of `main` and push the tag:

   ```bash
   git fetch origin main
   git tag vX.Y.Z origin/main
   git push origin vX.Y.Z
   ```

3. Wait for the CI run of the tag. It ends with a draft release.
4. From a clone of Spillway, up to date:

   ```bash
   scripts/release/sign.sh vX.Y.Z ~/.minisign/spillway-release.key ~/.minisign/spillway-release.pub
   ```

   The script checks that the tag is on `main`, downloads the draft, compares each file with
   `checksums.txt` and shows it. **Compare those lines with the log of the `release build`
   job**: a file replaced in the draft shows there. It then asks you to type the tag, asks
   minisign for the passphrase, signs, checks the signature against your public key and
   uploads it.
5. Publish, with the script and never from the web page or with `gh release edit`, which check
   nothing:

   ```bash
   scripts/release/publish.sh vX.Y.Z ~/.minisign/spillway-release.pub
   ```

   It downloads the draft again and publishes it only if it holds exactly the files of a release,
   they match `checksums.txt`, and the signature is there, from your key and for this version.
   **Publishing cannot be undone.**

The signature's trusted comment is `spillway vX.Y.Z`: the signed list of one version served
under another is refused.

## A release that went wrong

**Before publishing**, nothing is lost:

- The CI failed for a reason outside the code (network, runner): delete the draft if there is one
  (`gh release delete vX.Y.Z`, without `--cleanup-tag`), then run the failed jobs again.
- The code or a file is wrong: delete the draft and release a **new version**. Do not move the tag.

**After publishing**, the release cannot be repaired, and its tag name can never be used again, even
if the release is deleted:

1. Fix the code and release a new version (the next patch number). `self-update` never goes back to an older
   version, so that is also how an environment leaves the bad one.
2. Meanwhile, mark the bad one as a pre-release, so that no environment takes it by itself, and say
   why in its notes:

   ```bash
   gh release edit vX.Y.Z --prerelease --notes "Do not install: <reason>. Use <new version>."
   ```

3. Delete it only if it is dangerous to run (a leaked secret, a compromised build). Projects whose
   lock file pins that version can then no longer download it.

## What the signature covers

It says the operator released these files. It does not say the build was sound: a
compromised dependency of the build ends up in binaries that get signed. `self-update` never
installs without the key; `install` and `spillway-project` check the signature only where a
key is configured, and the checksums alone elsewhere. `spillway-project` does not check it for
a binary that root put in the [system cache](spillway-project.md#releases-and-cache).

## Lost or exposed key

There is one key, and no automatic rotation.

1. Generate a new pair (step 1) under another file name.
2. Replace `/etc/spillway/release.pub` on **every** remote environment (step 2), and every
   other copy of the public key (workstation, CI). Until then an environment refuses releases
   signed with the new key, and keeps what it runs.
3. Sign the next release with the new key.

A **lost** key changes nothing for the releases already published. An **exposed** key: do
step 2 first, everywhere, then check the published releases and their assets, and remove any
that you did not sign.
