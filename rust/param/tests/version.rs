// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Package metadata: the version (LTplus-AG/ifc-lite#12753) and the packaged licence.

#[test]
fn version_is_the_package_version() {
    assert_eq!(ifcx_param::VERSION, env!("CARGO_PKG_VERSION"));
}

#[test]
fn packaged_licence_is_the_repository_licence() {
    // The package carries its own copy, since cargo packages only files under the crate.
    assert_eq!(
        include_str!("../LICENSE"),
        include_str!("../../../LICENSE"),
        "rust/param/LICENSE must equal the repository's LICENSE"
    );
}
