// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// spec/vectors/hashes.json

import { derivedRecordFault, portsFault } from "../src/derived-record.ts";
import type { Body } from "../src/evaluate.ts";
import type { Mesh } from "../src/geometry.ts";
import { digest, digestText } from "../src/hash.ts";
import { identityPath, useSite } from "../src/identity.ts";
import { evaluateInstance } from "../src/instance.ts";
import { canonical, isObject, object, parseJson, type Json, type JsonObject } from "../src/json.ts";
import {
  bakedPath, bakeProfilePreimage, effectiveProfile, evaluationProjection, inputsPreimage, outputPreimage, overlay,
  packageProjection, portsPreimage,
} from "../src/projection.ts";
import { Library } from "../src/load.ts";
import { resolveStored } from "../src/resolve.ts";
import { bodyPreimage, dependencies, sourcePreimage } from "../src/stamp.ts";
import { suppliedMesh } from "../src/supplied.ts";
import { all, Collector, fail, notYet, pass, readJson, same, vectors, type Outcome } from "./suite.ts";

/** A computed preimage against the case's preimage, its bytes and its digest. */
export function preimage(computed: Json, expected: { preimage: Json; bytes: string; digest: string }): Outcome {
  return all(same(computed, expected.preimage), same(canonical(computed), expected.bytes), same(digest(computed), expected.digest));
}

/** The canonical documents that the example carriers embed; the vectors name some by their pin alone. */
export function embeddedDocuments(): Json[] {
  return ["catalog-products.ifcx", "casement-in-wall.ifcx"].flatMap((name) =>
    (readJson("docs/examples/" + name).data as JsonObject[]).flatMap((node) => {
      const text = isObject(node.attributes) ? node.attributes["ifcxparam::definition"] : undefined;
      return typeof text === "string" ? [parseJson(text)] : [];
    }));
}

export function runHashes(out: Collector): void {
  const file = vectors("hashes.json");
  const definitions = new Map<string, JsonObject>();
  const know = (document: Json) => {
    if (isObject(document)) definitions.set(`${String(document.id)}@${String(document.version)}`, document);
  };
  for (const document of embeddedDocuments()) know(document);
  for (const c of file.evaluation) know(c.document);
  for (const c of file.documents) if (c.canonical) know(parseJson(c.text));
  const definition = (pin: string) => {
    const found = definitions.get(pin);
    if (!found) throw new Error(`no document ${pin} in the file`);
    return found;
  };
  /** The digest computed for a case, by section and name, which the scenarios compare. */
  const digests = new Map<string, string>();
  const keep = (section: string, name: string, value: Json) => digests.set(`${section}/${name}`, digest(value));

  for (const c of file.encoding) {
    out.add("encoding", c.name, () => {
      const text = canonical(parseJson(c.json));
      return all(same(text, c.bytes), same(digestText(text), c.digest));
    });
  }
  for (const c of file.documents) {
    out.add("documents", c.name, () => {
      const isCanonical = canonical(parseJson(c.text)) === c.text;
      if (isCanonical) digests.set(`documents/${c.name}`, digestText(c.text));
      return all(same(isCanonical, c.canonical), same(isCanonical ? digestText(c.text) : undefined, c.digest));
    });
  }
  for (const [section, project] of [["evaluation", evaluationProjection], ["packages", packageProjection]] as const) {
    for (const c of file[section]) {
      out.add(section, c.name, () => {
        const projected = project(c.document);
        keep(section, c.name, projected);
        return preimage(projected, c);
      });
    }
  }
  for (const c of file.meshes) {
    out.add("meshes", c.name, () => {
      const text: string = c.text ?? canonical(c.preimage);
      const kind = c.text === undefined ? "mesh" : "definition";
      const id = digestText(text);
      return all(
        c.bytes === undefined ? pass : same(text, c.bytes),
        same(id, c.digest),
        same(`${kind}:${id.slice("sha256-".length)}`, c.childName),
        same(`${kind}/${id}`, c.pathName),
        same(identityPath(`${kind}/${id}`), c.path));
    });
  }
  for (const c of file.inputsHash) {
    out.add("inputsHash", c.name, () => {
      const computed = inputsPreimage(definition(c.definition), overlay(c.type ?? {}, c.occurrence ?? {}));
      keep("inputsHash", c.name, computed);
      return preimage(computed, c);
    });
  }
  for (const c of file.outputDigest) {
    out.add("outputDigest", c.name, () => {
      const computed = outputPreimage(c.layers, c.inherits);
      keep("outputDigest", c.name, computed);
      const id = digest(computed);
      return all(same(computed, c.preimage), same(id, c.digest), same("baked/" + id, c.pathName), same(bakedPath(id), c.path));
    });
  }
  for (const c of file.bakeProfileDigest) {
    out.add("bakeProfileDigest", c.name, () => {
      const computed = bakeProfilePreimage(effectiveProfile(definition(c.definition), c.bakeProfile.representations));
      keep("bakeProfileDigest", c.name, computed);
      return preimage(computed, c);
    });
  }
  for (const c of file.portsDigest) {
    out.add("portsDigest", c.name, () =>
      all(
        same(portsFault(c.record) as Json | undefined, c.expect),
        c.preimage === undefined ? pass : preimage(portsPreimage(c.record.ports), c)));
  }
  for (const c of file.derivedRecord) {
    out.add("derivedRecord", c.name, () => same(derivedRecordFault(c.record) as Json | undefined, c.expect));
  }
  const meshes = new Map<string, Mesh>();
  for (const c of file.meshes) {
    const text: string = c.text ?? canonical(c.preimage);
    const mesh = suppliedMesh(text, digestText(text));
    if (mesh) meshes.set(digestText(text), mesh);
  }
  const library = (c: any): Library => {
    const known = new Map(definitions);
    if (c.documentDigest !== undefined) {
      const chosen = file.documents.find((one: any) => one.digest === c.documentDigest);
      known.set(c.definition, parseJson(chosen.text) as JsonObject);
    }
    return new Library({
      definitions: known, packages: new Map([...known].filter(([, document]) => document.kind === "package")),
      meshPins: new Set(meshes.keys()), definitionDigest: (given, document) => digest(document) === given,
    });
  };
  /** The body a case is about: the top-level instance, or the generated child at its use site. */
  const evaluated = (c: any): { body: Body; from: Library } => {
    const from = library(c);
    const root = c.root ?? c;
    const document = from.options.definitions!.get(root.definition)!;
    const found = from.definition(root.definition, digest(document));
    if (!("definition" in found)) throw new Error(`${root.definition}: ${JSON.stringify(found)}`);
    const profile = (c.bakeProfile ?? c.preimage?.bakeProfile ?? { representations: [c.representation] }).representations;
    const outcome = evaluateInstance(from, resolveStored(from, found.definition, root.given), { profile, meshes });
    const result = outcome.status === "current" || outcome.status === "pending" ? outcome.evaluated : undefined;
    if (!result) throw new Error(JSON.stringify(outcome));
    if (!c.root) return { body: result.body, from };
    const child = at(result.body, c.useSite);
    if (!child) throw new Error(`no generated child at ${c.useSite}`);
    return { body: child, from };
  };
  const at = (body: Body, site: string): Body | undefined => {
    for (const child of body.children) {
      const own = useSite(child.steps);
      if (own === site) return child;
      const below = site.startsWith(own + "/") ? at(child, site.slice(own.length + 1)) : undefined;
      if (below) return below;
    }
    return undefined;
  };
  for (const c of file.sourceHash) {
    out.add("sourceHash", c.name, () => {
      const more = object();
      for (const member of ["cuts", "base"]) if (c[member] !== undefined) more[member] = c[member];
      // A case without its root gives the context that the parent would.
      if (c.context && !c.root) more.context = c.context;
      const computed = sourcePreimage(evaluated(c).body, more);
      keep("sourceHash", c.name, computed);
      return preimage(computed, c);
    });
  }
  for (const c of file.bodyKey) {
    out.add("bodyKey", c.name, () => {
      const { body, from } = evaluated(c);
      const computed = bodyPreimage(from, body, c.representation);
      keep("bodyKey", c.name, computed);
      return preimage(computed, c);
    });
  }
  for (const c of file.dependencies) {
    out.add("dependencies", c.name, () => {
      const source = file.sourceHash.find((one: any) => one.name === c.source);
      const computed = dependencies(evaluated(source).body);
      keep("dependencies", c.name, computed);
      return same(computed, c.dependencies);
    });
  }
  for (const c of file.scenarios) {
    out.add("scenarios", c.name, () => {
      for (const [section, a, b, relation] of c.compare) {
        const left = digests.get(`${section}/${a}`);
        const right = digests.get(`${section}/${b}`);
        if (left === undefined || right === undefined) return notYet(`needs ${section}`);
        if ((left === right) !== (relation === "same")) return fail(`${section}: ${a} and ${b} should ${relation}`);
      }
      return pass;
    });
  }
}
