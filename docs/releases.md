# Releases

A release is the five Linux x86_64 binaries, the
[desktop application](desktop.md#from-a-release) for Windows x64 and ARM64
(`spillway-desktop-x86_64-pc-windows-msvc.exe` and
`spillway-desktop-aarch64-pc-windows-msvc.exe`), their `checksums.txt` and
`checksums.txt.minisig`, a [minisign](https://jedisct1.github.io/minisign/) signature of the
checksums. CI builds it; **the operator signs it on their workstation**. The secret key and
its passphrase never go to GitHub: not in the repository, not in a secret, not in a job.

| Who | Does |
| --- | --- |
| CI, `release desktop` (read-only) | builds the application natively on x64 and ARM64, with a pinned toolchain and the view embedded |
| CI, `release build` (read-only) | checks the tag, builds with a pinned toolchain, writes the `checksums.txt` of all the files |
| CI, `release draft` (can write releases) | creates a **draft** release with those files |
| Operator | checks and signs the draft, then publishes it |

A draft is invisible to `install`, `self-update` and `spillway-project`.

## Once

Before the first publication, settle the application identifier of the desktop application:
`identifier` in `crates/spillway/src-tauri/tauri.conf.json` is still `dev.spillway.desktop`.
Windows keeps the data of the web view under it, so changing it after people run the application
leaves that data behind.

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

## Each release

1. Set `version` in the root `Cargo.toml` (and `Cargo.lock`), and bring that commit to
   `main`. The build refuses a tag that the binaries do not answer.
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
5. Publish:

   ```bash
   gh release edit vX.Y.Z --draft=false
   ```

The signature's trusted comment is `spillway vX.Y.Z`: the signed list of one version served
under another is refused.

If the CI job is run again, delete the unpublished draft first. A published release is never
rewritten: release a new version.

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
