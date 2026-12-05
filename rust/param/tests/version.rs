// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The crate's one public item reports the package version (LTplus-AG/ifc-lite#12753).

#[test]
fn version_is_the_package_version() {
    assert_eq!(ifcx_param::VERSION, env!("CARGO_PKG_VERSION"));
}
