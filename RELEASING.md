# Releasing

Both crates are released together, under one version. A release happens only when you start it.

## Every release

1. On a machine with a GPU, run `cargo test --workspace`. GitHub's machines have none, so they skip the GPU tests.
2. If the middle number goes up, add a row for it to the tables of versions in `README.md` and `crates/bevy_hrc_lighting/README.md`, and say what to change in `UPGRADING.md`. The workflow stops if a table has no row.
3. Give the version a section in `CHANGELOG.md`, such as `## 0.2.0`. It becomes the top of the GitHub release's description, above GitHub's own list of the pull requests merged, so write its links out in full. `scripts/release-notes.sh 0.2.0` prints what will go in. The workflow stops if there's no section.
4. Push to `main` and wait for CI to pass.
5. On GitHub: **Actions → Release → Run workflow**. Type the version, such as `0.2.0`, and run it. Tick *dry run* to check it without publishing: the run's page then shows the notes from the changelog.

The workflow runs CI again, sets the version, publishes `hrc_lighting` then `bevy_hrc_lighting`, tags the commit `v0.2.0` and makes a GitHub release with the changelog's notes. If it fails partway, run it again with the same version: it skips what's already published.

**Choosing the version.** Before 1.0, raise the middle number for anything that could break someone's code (including a new Bevy or wgpu version) and the last for everything else.

A published version can't be replaced, or deleted on its own. If one is broken, *yank* it (`cargo yank --version 0.2.0 hrc_lighting`), which stops new projects picking it up, and release a fixed one.

A whole crate can be deleted, from its *Settings* page on crates.io, only within 72 hours of first being published (or later, while hardly anyone downloads it), and only if no other crate there depends on it. Its name can't be used again for 24 hours, by anyone, and after that anyone can take it.

## The first release

crates.io only lets a workflow publish a crate that already exists, so the first version of each goes up by hand. You do this once.

1. **Sign in.** Go to [crates.io](https://crates.io) and choose *Log in with GitHub*. There's no separate account.
2. **Confirm your email.** Under *Account Settings → Profile*, add an address and click the link they send. You can't publish without it.
3. **Make a token.** Under *Account Settings → API Tokens*, make one that expires in a day or so, with the scope **publish-new**. Copy it: it's shown once.
4. **Give it to Cargo.** Run `cargo login` and paste the token when it asks. Don't put it on the command line or in a file here.
5. **Check, then publish,** from a clean checkout of `main`:

   ```
   cargo publish --workspace --dry-run
   cargo publish --workspace
   ```

   Cargo publishes the engine first and waits for it to appear before the plugin.
6. **Tidy up.** Run `cargo logout` and revoke the token on the website. You won't need another.
7. **Let the workflow publish from now on.** For each crate, on its crates.io page: *Settings → Trusted Publishing → Add*, then GitHub with:

   | Field | Value |
   | --- | --- |
   | Repository owner | `elexisvenator` |
   | Repository name | `bevy-hrc-lighting` |
   | Workflow filename | `release.yml` |
   | Environment | leave empty |

   crates.io then trusts that one workflow in this repository, so no password or token is stored anywhere.
8. **Tag it.** Run the Release workflow with the version you just published (`0.1.0`). It finds both crates already there, skips them, and makes the tag and the GitHub release.
