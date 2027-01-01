// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// spec/vectors/identity.json and spec/vectors/transforms.json

import { axesFault, columns, compose, place, transform, type FrameValue, type Vec3 } from "../src/frames.ts";
import { addressName, childName, globalId, IDENTITY_NAMESPACE, identityPath, isKey, useSite, type Step } from "../src/identity.ts";
import { uuid5 } from "../src/hash.ts";
import { all, Collector, fail, same, vectors } from "./suite.ts";

export function runIdentity(out: Collector): void {
  const file = vectors("identity.json");
  out.add("namespace", "the identity namespace", () =>
    all(same(uuid5(file.namespace.url, file.namespace.name), file.namespace.uuid), same(IDENTITY_NAMESPACE, file.namespace.uuid)));
  for (const c of file.cases) {
    out.add("cases", c.name, () => {
      const steps: Step[] = c.steps;
      const site = useSite(steps);
      const path = identityPath(addressName(c.parentPath, steps));
      return all(
        same(steps.every((s) => s.keys.every(isKey)), true),
        same(site, c.useSite),
        same(childName(site), c.childName),
        same(addressName(c.parentPath, steps), c.preimage),
        same(path, c.path),
        same(globalId(path), c.globalId));
    });
  }
  for (const c of file.errors) {
    out.add("errors", c.name, () => {
      const bad = (c.steps as Step[]).flatMap((s) => s.keys).find((key) => !isKey(key));
      return bad === undefined ? fail("no key is refused") : same(`key ${JSON.stringify(bad)}`, c.error);
    });
  }
  for (const c of file.globalIds) out.add("globalIds", c.path, () => same(globalId(c.path), c.globalId));
}

const vec = (v: string[]): Vec3 => [Number(v[0]), Number(v[1]), Number(v[2])];
const text = (v: readonly number[]): string[] => v.map((n) => (Object.is(n, -0) ? "-0" : String(n)));
const frame = (f: any): FrameValue => ({
  origin: f.origin ? vec(f.origin) : [0, 0, 0],
  ...(f.axis ? { axis: vec(f.axis) } : {}),
  ...(f.refDirection ? { refDirection: vec(f.refDirection) } : {}),
});

export function runTransforms(out: Collector): void {
  const file = vectors("transforms.json");
  for (const c of file.cases) {
    out.add("cases", c.name, () => {
      const frames: FrameValue[] = c.frames.map(frame);
      const faults = frames.filter((f) => f.axis && axesFault(f.axis, f.refDirection!));
      let point = vec(c.point);
      for (const f of frames) point = place(columns(f), point);
      const axes = frames.map(columns).map((f) => ({ x: text(f.x), y: text(f.y), z: text(f.z) }));
      return all(same(faults.length, 0), same(axes, c.axes), same(text(point), c.result));
    });
  }
  for (const c of file.placements) {
    out.add("placements", c.name, () => same(transform(compose(c.frames.map(frame))).map(text), c.transform));
  }
  for (const c of file.errors) {
    out.add("errors", c.name, () => {
      const f = frame(c.frame);
      if (!f.axis !== !f.refDirection) return same("axis without refDirection, or the reverse", c.error);
      return same(axesFault(f.axis!, f.refDirection!)?.reason, c.error);
    });
  }
}
