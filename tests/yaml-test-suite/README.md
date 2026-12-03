# yaml-test-suite

`data/` is a copy of a `data-YYYY-MM-DD` release tag of
<https://github.com/yaml/yaml-test-suite>. The tag in use is in `TAG`.

Refresh it with `./refresh.sh [tag]` (the newest `data-*` tag by default), then
run `YAML_TEST_SUITE_BLESS=1 cargo test --test yaml-test-suite` to regenerate
`known-failures.txt`.

`YAML_TEST_SUITE_REPORT=1 cargo test --test yaml-test-suite -- --nocapture`
prints every failing case with its reason. See `tests/yaml-test-suite.rs` for
the checks.
