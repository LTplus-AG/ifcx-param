# Third-party code in the Python wheel

The extension module `ifcx_param/_native` holds these crates compiled. All are used under the MIT licence
below. `NOTICE.md` covers the math library. `build.py` fails when a Cargo dependency of the module is not
listed here. It does not see the crates inside the Rust standard library, so check those when the toolchain
changes.

| Crate | Copyright |
|---|---|
| `cap` | Alec Mocatta (no copyright line in its licence file) |
| `libc` | Copyright (c) The Rust Project Developers |
| `once_cell` | Aleksey Kladov (no copyright line in its licence file) |
| `portable-atomic`, on platforms without 64-bit atomics | Taiki Endo (no copyright line in its licence file) |
| `pyo3`, `pyo3-ffi` | Copyright (c) 2023-present PyO3 Project and Contributors |
| `tinyvec` | Lokathor (no copyright line in its licence file) |
| `unicode-normalization` | Copyright (c) 2015 The Rust Project Developers |
| The Rust standard library | Copyright (c) The Rust Project Contributors |
| `cfg-if`, `rustc-demangle`, part of the Rust standard library | Copyright (c) 2014 Alex Crichton |
| `addr2line`, part of the Rust standard library | Copyright (c) 2016-2018 The gimli Developers |
| `gimli`, `object`, part of the Rust standard library | Copyright (c) 2015 The Gimli Developers |
| `hashbrown`, part of the Rust standard library | Copyright (c) 2016 Amanieu d'Antras |
| `memchr`, part of the Rust standard library | Copyright (c) 2015 Andrew Gallant |
| `miniz_oxide`, part of the Rust standard library | Copyright (c) 2017 Frommi, (c) 2017-2024 oyvindln |
| `adler2`, part of the Rust standard library | Jonas Schievink (no copyright line in its licence file) |

## MIT licence

```text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

## Example files

These are ours and not from a third party. The copies of example definitions and data packages in `ifcx_param/suite` are
CC0 1.0 (`LICENSE-CC0-1.0.txt`), also where one says `Apache-2.0` in `licence`. The
[parts from outside](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/README.md#licence) in them are not covered.
`vectors/hashes.json` holds codes and dictionary links of ETIM. They contain information from the ETIM
classification model and ETIM MC, which are made available under the [ODC Attribution License](https://opendatacommons.org/licenses/by/1-0/).

## Material classes

Vector files in `ifcx_param/suite` hold links to material classes of the Midas Heritage Dictionary of the Forum on
Information Standards in Heritage, which is under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).

## Stock schemas

The module also holds five short descriptors of `bsi::` and `usd::` keys that buildingSMART publishes on
ifcx.dev (`rust/param/src/schema/stock.json`), and `write_layer` copies those a file uses into it. The `bsi::`
ones come from files by buildingSMART International, the `usd::` ones from a file that names OpenUSD as its author.

These files state no licence. The maintainer accepts that while IFCX is alpha (2026-12-23), so the wheel contains and
copies them ([Licence](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/README.md#licence)). This is not a
permission from either, and the MIT licence above does not cover these descriptors.

## Unicode data

`unicode-normalization` and the Rust standard library hold tables made from the
Unicode Character Database.

```text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2023 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
```
