/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/// <reference types="vite/client" />
/// <reference types="@webgpu/types" />

declare module '*.wasm?url' {
  const url: string;
  export default url;
}
declare module 'ifcx-param/wasm?url' {
  const url: string;
  export default url;
}
