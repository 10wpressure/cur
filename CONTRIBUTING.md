# Releasing cur

Use the next development version (for example `0.3.0-dev`) in `Cargo.toml`
and `Cargo.lock` with the first post-release change. Use the exact release
version for the candidate and signed tag. Keep version reporting independent
of Git so a packaged crate works without a checkout.
Run `cargo clippy --locked --all-targets -- -D warnings`,
`cargo test --locked`, `tests/install-flags.sh` and
`cargo package --list --locked` from a clean checkout. Check the file list
and run `cargo publish --dry-run --locked --registry crates-io`.

Check that README and docs/installation.md use the same mise command.
In a temporary HOME, test the documented provider settings with both the
current published binary and the candidate. Seed both catalogs and run
`cur search ton` with curl off PATH. Verify the version and the resolved ID.
For the 0.2.0 to 0.3.0 transition, run both binaries by absolute path with
the same temporary HOME. Use a config with Frankfurter only, the TON alias
and a GRAM override. Both must resolve TON to the selected GRAM ID. Save
this file. Only the new binary should list `default_target` in `--help`.
Prepend `default_target = "USD"` to the file. Verify `cur 0 ton` equals
`cur 0 ton usd` on the candidate and the old binary rejects the key.
Restore the original file and confirm the old binary works again. Compare
the restored config byte for byte and verify there were no network calls.

Link older binaries to their tagged examples. Wait for publication before
recommending a new version pin.

Create a signed tag matching the version and push it. For example, for 0.3.0 run

```sh
git tag -s v0.3.0 -m "cur v0.3.0"
git verify-tag v0.3.0
git push origin refs/tags/v0.3.0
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
