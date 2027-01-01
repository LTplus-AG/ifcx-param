# Third-party code in the npm package

`pkg/ifcx_param_wasm_bg.wasm` holds these crates compiled, and `pkg/ifcx_param_wasm.js` is written by
`wasm-bindgen`. All are used under the MIT licence below. `NOTICE.md` covers the math
library. `build.mjs` fails when a Cargo dependency of the build is not listed here. It does not see the
crates inside the Rust standard library, so check those when the toolchain changes.

| Crate | Copyright |
|---|---|
| `cap` | Alec Mocatta (no copyright line in its licence file) |
| `cfg-if` | Copyright (c) 2014 Alex Crichton |
| `dlmalloc`, part of the Rust standard library | Copyright (c) 2014 Alex Crichton |
| `tinyvec` | Lokathor (no copyright line in its licence file) |
| `unicode-ident` | David Tolnay (no copyright line in its licence file) |
| `unicode-normalization` | Copyright (c) 2015 The Rust Project Developers |
| `wasm-bindgen`, `wasm-bindgen-shared` | Copyright (c) 2014 Alex Crichton |
| The Rust standard library | Copyright (c) The Rust Project Contributors |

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

## Unicode data

`unicode-normalization`, `unicode-ident` and the Rust standard library hold tables made from the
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

## Example files

These are ours and not from a third party. The definitions and data packages in `pkg/tool-data.js`, and the copies of
them in `pkg/suite`, are CC0 1.0 (`LICENSE-CC0-1.0.txt`), also where one says `Apache-2.0` in `licence`. The
[parts from outside](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/README.md#licence) in them are not covered.

## ETIM codes

Two examples in `pkg/tool-data.js`, the wall basin and the pipe elbow, hold codes and dictionary links of ETIM, and so
does `pkg/suite/vectors/hashes.json`. They contain information from the ETIM classification model and ETIM MC, which are
made available under the
[ODC Attribution License](https://opendatacommons.org/licenses/by/1-0/).

## Material classes

The skill, examples in `pkg/tool-data.js` and vector files in `pkg/suite` hold links to material classes of the Midas
Heritage Dictionary of the Forum on Information Standards in Heritage, which is under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
