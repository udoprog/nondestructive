# toml-test

`data/` is a copy of the `valid` and `invalid` cases of a release tag of
<https://github.com/toml-lang/toml-test>, restricted to the TOML 1.0.0 file
list (`tests/files-toml-1.0.0`) where the tag has one. The tag in use is in
`TAG`.

Refresh it with `./refresh.sh [tag]` (the newest `v*` tag by default), then
run `TOML_TEST_BLESS=1 cargo test --test toml-test` to regenerate
`known-failures.txt`.

`TOML_TEST_REPORT=1 cargo test --test toml-test -- --nocapture` prints every
failing case with its reason. See `tests/toml-test.rs` for the checks.
