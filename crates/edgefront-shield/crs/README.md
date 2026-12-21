# OWASP Core Rule Set 4.10.0

The rules of the OWASP Core Rule Set, version 4.10.0 (tag `v4.10.0`, commit
23196d6a8b3ee2b668bbc26750954501342bfee4 of
https://github.com/coreruleset/coreruleset), copied unchanged: `rules/` and
`crs-setup.conf.example`. They are Apache-2.0 licensed; see `LICENSE`.

edgefront-shield's tests load every file here through the SecLang parser
(`tests/crs_load.rs`), so a change to the parser that stops CRS loading
fails the gate. To update, replace `rules/` and `crs-setup.conf.example`
with a newer tag's and change the version above.
