# Make a release

A version tag makes a draft release with signed files for Windows and macOS. A person tries them and publishes the draft. The app does not update itself: users install a new version over the old one.

## Before the first release

FrostLogic AB signs, with the same accounts and keys as [oIDE](https://github.com/frostlogic-ab/oIDE). GitHub shows a secret to nobody, so it cannot be copied from there. Someone who has the keys sets them here:

1. In this repository, open **Settings** > **Environments** and make one with the name `release`.
2. Under **Deployment branches and tags**, choose **Selected branches and tags**, and add the branch `main` and the tag `v*`. Without this, anyone who can push a branch can use the keys from it.
3. Add the secrets and variables below to this environment, not to the whole repository. `gh secret set NAME --env release --repo frostlogic-ab/building-simulator` asks for the value, so that it is not in the history of your terminal.
4. Under **Settings** > **Rules**, let only those who make releases create tags that match `v*`.

### Secrets

| Name | What it is |
|---|---|
| `AZURE_TENANT_ID` | The directory in Microsoft Entra |
| `AZURE_CLIENT_ID` | The app registration there that may sign |
| `AZURE_CLIENT_SECRET` | Its password. It expires on the day chosen in Entra |
| `CSC_LINK` | The certificate "Developer ID Application" with its private key: the `.p12` file in base64 |
| `CSC_KEY_PASSWORD` | The password of that file |
| `APPLE_API_KEY` | The key of App Store Connect for notarisation: the whole text of the `.p8` file |
| `APPLE_API_KEY_ID` | The ID of that key |
| `APPLE_API_ISSUER` | The issuer ID, from the same page |

### Variables

These are not secret, and belong to the same environment. Take the values from the oIDE repository.

| Name | What it is |
|---|---|
| `AZURE_SIGNING_ENDPOINT` | The address of Microsoft's signing service in the region of the account |
| `AZURE_SIGNING_ACCOUNT` | The name of the signing account |
| `AZURE_SIGNING_PROFILE` | The name of the certificate profile in it |
| `AZURE_SIGNING_PUBLISHER` | The name in the certificate, exactly |
| `MAC_SIGNING_IDENTITY` | The name in Apple's certificate, as `Name (TEAMID)`, without "Developer ID Application:" |

The names are also in `scripts/signing.mjs`, which decides what is missing.

### Try the keys

On the Actions page of GitHub, open **Package**, choose **Run workflow** on `main` and turn on **Sign the packages**. It signs and checks both files without a tag or a release.

## Make a version

1. **Choose the number** and set it in both places. From the root of the repository:

   ```
   npm version 0.2.0 --no-git-tag-version --prefix app
   ```

   Then set the same `version` under `[workspace.package]` in `Cargo.toml`, and run `cargo update --workspace` for `Cargo.lock`.

2. **Write what is new** in `CHANGELOG.md`, under `## 0.2.0`. The app and the page of the release show it, so write for those who use the app.
3. **Check it** with `node scripts/check.mjs release`, and merge it into `main`.
4. **Tag that commit on `main`:**

   ```
   git tag v0.2.0
   git push origin v0.2.0
   ```

A number with a hyphen, such as `0.2.0-beta.1`, becomes a pre-release.

## What the tag starts

`.github/workflows/release.yml` does this, and stops at the first part that fails:

| Job | What it does |
|---|---|
| **Version and keys** | The tag, the app, the core and the BMS have the same version, it has changes in `CHANGELOG.md`, and the commit is on `main`. Then it looks for the keys |
| **Checks** | All tests and the licence check, as for a pull request |
| **Packages** | Makes both files, signs them, installs them, checks the signatures and tests the installed app with the office template. Apple notarises both the app and the disk image |
| **Draft release** | Both files, `SHA256SUMS.txt` and the changes |

**Without all keys,** the packages are made and tested but not signed. The last job then fails and names what is not set. The unsigned files are on the page of the run, for tests only.

## Publish it

1. Download both files from the draft, on a Windows PC and on a Mac that have never had the app.
2. Install and start each one as in [install.md](install.md), and start a building from the template **Office**.
3. Note any question from the system that install.md does not explain.
4. Open the draft on the page **Releases**, and choose **Publish release**.

If something is wrong, delete the draft and make a new version. If a job failed for a reason outside the code, run the failed jobs again: the draft gets the new files.

## Keep the keys safe

- **Only the two steps that sign get the keys.** Tests, build scripts and packages from others do not see them. A signed build uses no cache from earlier runs.
- **Only `main` and version tags get them,** by the rule of the environment `release`. The workflows also refuse to sign a commit that is not on `main`, but a branch could change that. The rule cannot be changed from a branch.
- **If a key has leaked,** revoke it at Microsoft or Apple first, and then set a new one here and in oIDE.
