# Releasing cur

Update the version of `cur-cli` in `Cargo.toml` and `Cargo.lock` on `master`.
Run `cargo clippy --locked --all-targets -- -D warnings`,
`cargo test --locked`, `tests/install-flags.sh` and
`cargo package --list --locked` from a clean checkout. Check the file list
and run `cargo publish --dry-run --locked --registry crates-io`.

Create a signed tag matching the version and push it. For example, for 0.1.2 run

```sh
git tag -s v0.1.2 -m "cur v0.1.2"
git verify-tag v0.1.2
git push origin refs/tags/v0.1.2
```

The [release workflow](.github/workflows/release.yml) runs Clippy, Rust tests
and installer flag tests on Linux. Each platform builds and checks its own
archive. The Apple Silicon build also compiles the Swift helper. Download
both archives from the draft, verify `SHA256SUMS` and review the notes.

Run [Publish cur](https://github.com/10wpressure/cur/actions/workflows/publish.yml)
from `master` with the signed tag. Leave **publish** unchecked to test packaging
and authentication, including for an already published version. Check it to
publish `cur-cli` to crates.io and then make the GitHub draft public. If only
the last step fails, verify the crate on crates.io and publish the matching
draft manually.

[Trusted Publishing](https://crates.io/docs/trusted-publishing) uses
`10wpressure/cur`, workflow `publish.yml` and the `crates-io` environment
restricted to the `master` branch. The registry job uses short-lived OIDC
credentials. No crates.io token is needed in GitHub secrets.

After publication, the [Homebrew tap](https://github.com/10wpressure/homebrew-tap/actions/workflows/cur.yml)
checks for new stable releases every six hours. Run its workflow on `main`
to update sooner. Automated Homebrew tests run on Linux. Select `full_test`
to test Homebrew on macOS too. Keep the archive names stable and put only
`cur` under `bin/` so mise can expose the command without adding the installer
to `PATH`.
