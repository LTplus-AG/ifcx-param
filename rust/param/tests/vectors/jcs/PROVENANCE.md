# Provenance of the RFC 8785 vectors

`rfc8785.json` is a byte-identical copy of the shared vector file that gates the TypeScript
canonicaliser.

| | |
|---|---|
| Source repository | https://github.com/LTplus-AG/ifc-lite |
| Source path | `tests/vectors/jcs/rfc8785.json` |
| Source commit | `dbad45bbd8fdbb873722ddfc760528a5655ebc32` (PR #12778, "feat(ifcx): add an RFC 8785 canonicaliser with shared vectors") |
| SHA-256 | `7abd32e10dfbafd01d363f60fcdd758e2ddfcd2ea0cd96f5be09374d718a6eda` |

Check the copy with `shasum -a 256 rfc8785.json`. Do not edit it here. A change goes to ifc-lite
first, then the file is copied again and this table updated, so both canonicalisers keep passing
one file.

`numbers.txt` is generated here, not copied: `gen-numbers.mjs` writes it, and its header says
what it holds and which Node version produced it. The vector file has no such corpus because it
reproduces the RFC's samples by hand. Regenerate and review the diff.
