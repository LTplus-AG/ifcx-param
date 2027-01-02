// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Files of hosts in hosts, three deep, some openings of which fall short: each node of the file is what the rule says
//! of it (`spec/cuts.md`, Which host is cut, and when).

use std::collections::{BTreeMap, BTreeSet};

use ifcx_param::definition::{FileLimits, Meshes, Resolve};
use ifcx_param::document::Document;
use ifcx_param::hash::{digest, output_digest};
use ifcx_param::jcs::{parse, Value as JcsValue};
use ifcx_param::kernel::Mesh;
use ifcx_param::layer::write;
use ifcx_param_cut_check::solid::{cross, dot, length, sub, Point, Solid};
use ifcx_param_cut_check::{compare, meet, scenes, turn, Failed, IfcLite, Random, NOT_CLOSED};
use serde_json::{json, Value};

const EXAMPLE: &str = include_str!("../../../docs/examples/catalog-products.ifcx");

/// A host: a block whose back is `size[1]` behind its front, and the openings in it.
struct Host {
    path: String,
    size: Point,
    /// Where it stands in the one around it, turned by `angle` about z.
    at: Point,
    angle: f64,
    /// What it takes away from that, in its own frame.
    void: [Point; 2],
    /// Whether an end of that falls short.
    short: bool,
    openings: Vec<Host>,
}

impl Host {
    /// A host of `size` and the openings in it, `deep` more levels of them.
    fn new(random: &mut Random, size: Point, deep: usize, used: &mut BTreeSet<String>) -> Self {
        // The order of the paths is not that of the levels.
        let path = loop {
            let path = format!("n{:05}", random.below(100_000));
            if used.insert(path.clone()) {
                break path;
            }
        };
        let count = if deep == 0 { 0 } else { random.below(4) };
        let openings = (0..count).map(|_| {
            let part = |random: &mut Random, whole: f64| mm(random.within(0.1, 0.35) * whole);
            let (wide, high) = (part(random, size[0]), part(random, size[2]));
            let inner = [wide, mm(size[1] * random.within(0.2, 0.6)), high];
            let mut host = Self::new(random, inner, deep - 1, used);
            let place = |random: &mut Random, whole: f64, own: f64| {
                mm(random.within(0.2 * whole, 0.8 * whole - own))
            };
            host.at = [
                place(random, size[0], wide),
                0.0,
                place(random, size[2], high),
            ];
            let (mut front, mut back) = (-0.01, size[1] + 0.01);
            host.short = random.one_in(4);
            if host.short {
                let gap = random.of(&[0.0, 0.0005, -0.0005, 0.000_98]);
                match random.one_in(2) {
                    true => front = -gap,
                    false => back = size[1] + gap,
                }
            } else if random.one_in(2) {
                // Turned, and deep enough for that.
                host.angle = random.within(-0.05, 0.05);
                front = mm(-0.02 - wide * 0.06);
                back = mm(size[1] + 0.02 + wide * 0.06);
            }
            host.void = [[0.0, front, 0.0], [wide, back, high]];
            host
        });
        let openings = openings.collect();
        Self {
            path,
            size,
            at: [0.0; 3],
            angle: 0.0,
            void: [[0.0; 3]; 2],
            short: false,
            openings,
        }
    }

    fn all(&self) -> Vec<&Self> {
        let inner = self.openings.iter().flat_map(Self::all);
        std::iter::once(self).chain(inner).collect()
    }

    /// Whether it has a result: no opening that has one falls short in it, and it is none of `refused`, which the kernel did not cut.
    fn result(&self, refused: &BTreeSet<&str>) -> bool {
        let short = |o: &Self| o.short && o.result(refused);
        !refused.contains(self.path.as_str()) && !self.openings.iter().any(short)
    }

    /// The voids of its openings that have a result, in its frame.
    fn voids(&self, refused: &BTreeSet<&str>) -> Vec<Solid> {
        let cutting = self.openings.iter().filter(|o| o.result(refused));
        let placed = cutting.map(|o| {
            let (sin, cos) = turn(o.angle);
            Solid::block(o.void[0], o.void[1]).map(|[x, y, z]| {
                [
                    o.at[0] + x * cos - y * sin,
                    o.at[1] + x * sin + y * cos,
                    o.at[2] + z,
                ]
            })
        });
        placed.collect()
    }

    /// The first of its openings, by path, that has a result and falls short in it.
    fn first_short(&self, refused: &BTreeSet<&str>) -> Option<&str> {
        let short = self
            .openings
            .iter()
            .filter(|o| o.short && o.result(refused));
        short.map(|o| o.path.as_str()).min()
    }

    /// Its entry in the stamp of the host around it: where it was put, and the digest of the void that the file holds, which is the
    /// block it declares.
    fn entry(&self, nodes: &BTreeMap<&str, &Value>) -> Result<Value, String> {
        let void = mesh_of(nodes, &self.path, "Void");
        let same = |a: Point, b: Point| length(sub(a, b)) < 1e-9;
        let block = Solid::block(self.void[0], self.void[1]);
        let declared = |p: &Point| block.corners().any(|q| same(*p, q));
        let volume = mesh_volume(&void);
        if void.points.len() != 8
            || !void.points.iter().all(declared)
            || !block
                .corners()
                .all(|q| void.points.iter().any(|p| same(*p, q)))
            || (volume - block.volume()).abs() > 1e-9
        {
            return Err(format!("the void of {} is {void:?}", self.path));
        }
        let child = nodes[self.path.as_str()]["children"]["Void"].as_str();
        let node = nodes[child.unwrap_or_default()];
        if node.get("inherits").is_some_and(|i| *i != json!({})) {
            return Err(format!("the void of {} inherits: {node}", self.path));
        }
        let JcsValue::Object(attributes) = value(&node["attributes"]) else {
            return Err(format!("the void of {} has no attributes", self.path));
        };
        let digest = output_digest(&attributes, &BTreeMap::new()).map_err(|e| format!("{e:?}"))?;
        Ok(json!({
            "child": self.path, "void": "Void", "digest": digest, "transform": self.transform()
        }))
    }

    fn definition(&self, opening: bool) -> String {
        let block = |id: &str, low: Point, high: Point| {
            let side = |k: usize| json!([format!("= {} m", low[k]), format!("= {} m", high[k])]);
            json!({"id": id, "op": "block", "x": side(0), "y": side(1), "z": side(2)})
        };
        let mut source = json!({
            "form": "source", "kind": "definition", "id": format!("example.org/check/{}", self.path),
            "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcWall", "inputs": {},
            "representations": [{"identifier": "Body", "ops": [block("b", [0.0; 3], self.size)]}]
        });
        if opening {
            let hole = block("h", self.void[0], self.void[1]);
            source["interface"] = json!({"voids": {"hole": hole}});
        }
        let document = Document::load(&source.to_string());
        let document = document.unwrap_or_else(|errors| panic!("{errors:?}"));
        document.canonical().to_string()
    }

    fn transform(&self) -> [[f64; 4]; 4] {
        let (sin, cos) = turn(self.angle);
        let [x, y, z] = self.at;
        [
            [cos, sin, 0.0, 0.0],
            [-sin, cos, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [x, y, z, 1.0],
        ]
    }
}

fn mm(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

struct Bundle(BTreeMap<String, String>, Meshes);

impl Resolve for Bundle {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.0.get(digest).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.1)
    }
}

/// `v` with every number as the f64 it stands for.
fn value(v: &Value) -> JcsValue {
    parse(&v.to_string()).expect("JSON")
}

fn mesh_volume(mesh: &Mesh) -> f64 {
    let cone = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| mesh.points[i as usize]);
        dot(a, cross(b, c)) / 6.0
    };
    mesh.triangles.iter().map(cone).sum()
}

fn class(code: &str) -> Value {
    let uri = "https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/";
    json!({"bsi::ifc::class": {"code": code, "uri": format!("{uri}{code}")}})
}

/// The mesh child `name` of the node at `path`, empty where there is none.
fn mesh_of(nodes: &BTreeMap<&str, &Value>, path: &str, name: &str) -> Mesh {
    let Some(child) = nodes[path]["children"][name].as_str() else {
        return Mesh::default();
    };
    let mesh = &nodes[child]["attributes"]["usd::usdgeom::mesh"];
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let indices: Vec<u32> = list(&mesh["faceVertexIndices"])
        .iter()
        .map(|v| v.as_u64().expect("an index") as u32)
        .collect();
    Mesh {
        points: list(&mesh["points"])
            .iter()
            .map(|p| [0, 1, 2].map(|i| p[i].as_f64().expect("a number")))
            .collect(),
        triangles: indices.chunks(3).map(|t| [t[0], t[1], t[2]]).collect(),
    }
}

/// How many hosts were cut, were refused, and stand in another one.
type Counts = [usize; 3];

fn scene(random: &mut Random) -> Result<Counts, Failed> {
    let size = [
        random.within(3.0, 8.0),
        random.within(0.1, 0.5),
        random.within(2.0, 4.0),
    ]
    .map(mm);
    let wall = Host::new(random, size, 3, &mut BTreeSet::new());
    let hosts = wall.all();
    let mut bundle = Bundle(BTreeMap::new(), Meshes::new());
    let mut occurrences = Vec::new();
    for host in &hosts {
        let top = host.path == wall.path;
        let definition = host.definition(!top);
        let digest = digest(definition.as_bytes());
        // A mirrored wall is cut in its own frame like any other.
        let transform = match top && random.one_in(2) {
            true => json!([[-1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]]),
            false => json!(host.transform()),
        };
        let children: BTreeMap<&str, &str> = host
            .openings
            .iter()
            .map(|o| (o.path.as_str(), o.path.as_str()))
            .collect();
        occurrences.push(json!({
            "path": host.path,
            "ref": {"definition": format!("example.org/check/{}@1.0.0", host.path), "digest": digest},
            "attributes": {"usd::xformop": {"transform": transform}},
            "children": children
        }));
        bundle.0.insert(digest, definition);
    }
    let example: Value = serde_json::from_str(EXAMPLE).expect("the example is JSON");
    let input = json!({
        "header": {"id": "check", "dataVersion": "1.0.0", "author": "check", "timestamp": "2027-01-01T00:00:00Z"},
        "project": "project",
        "nodes": [{"path": "project", "attributes": class("IfcProject"), "children": {"Wall": wall.path}}],
        "types": [],
        "occurrences": occurrences,
        "schemas": {"usd::xformop": example["schemas"]["usd::xformop"]}
    });
    let input = parse(&input.to_string()).expect("the input is JSON");
    let layer = write(
        &input,
        &bundle,
        FileLimits::default(),
        &mut IfcLite::default(),
    );
    let layer = layer.map_err(|issues| format!("the input is refused: {issues:?}"))?;
    let file: Value = serde_json::from_str(&layer.json).map_err(|e| e.to_string())?;
    let nodes: BTreeMap<&str, &Value> = (file["data"]
        .as_array()
        .ok_or_else(|| "no data".to_string())?
        .iter())
    .filter_map(|node| Some((node["path"].as_str()?, node)))
    .collect();

    // Those the kernel did not cut although it should.
    let not_closed = format!("kernelBoolean at BodyBase: {NOT_CLOSED}");
    let by_kernel = layer
        .issues
        .iter()
        .filter(|i| i.diagnostic.message == not_closed);
    let by_kernel: BTreeSet<&str> = by_kernel.filter_map(|i| i.node.as_deref()).collect();
    if let Some(host) = hosts
        .iter()
        .find(|h| by_kernel.contains(h.path.as_str()) && !meet(&h.voids(&by_kernel)))
    {
        let path = &host.path;
        return Err(format!("the kernel refused {path}, whose openings are apart").into());
    }
    // Every host without a result has one issue: the first of its openings that falls short, and only then what the kernel says.
    let refused = hosts.iter().filter_map(|host| {
        let (path, short) = (host.path.as_str(), host.first_short(&by_kernel));
        let overshoot = |child: &str| {
            format!("voidOvershoot: Void of {child} has a face less than 1 mm from one of BodyBase")
        };
        match short {
            Some(child) => Some((path, "voidOvershoot", overshoot(child))),
            None if by_kernel.contains(path) => Some((path, "kernelBoolean", not_closed.clone())),
            None => None,
        }
    });
    let mut refused: Vec<(&str, &str, String)> = refused.collect();
    refused.sort();
    let issues = layer.issues.iter().map(|i| {
        let (node, what) = (i.node.as_deref(), &i.diagnostic);
        let code = what.code.unwrap_or_default();
        (node.unwrap_or_default(), code, what.message.clone())
    });
    let mut issues: Vec<(&str, &str, String)> = issues.collect();
    issues.sort();
    if issues != refused {
        return Err(format!("the issues should be {refused:?}: {:?}", layer.issues).into());
    }
    let mut counts = [0, refused.len(), 0];
    for host in hosts {
        let path = &host.path;
        let attributes = &nodes[path.as_str()]["attributes"];
        let record = &attributes["ifcxparam::derived"];
        let code = refused.iter().find(|(node, _, _)| node == path);
        let marker = code.map(|(_, code, _)| json!({"status": "failed", "reason": code}));
        if attributes.get("ifcxparam::stale") != marker.as_ref() {
            return Err(format!("{path} is not marked {marker:?}: {attributes}").into());
        }
        if record.is_object() != host.result(&by_kernel) {
            return Err(format!("{path} has the record {record}").into());
        }
        if !host.result(&by_kernel) {
            continue;
        }
        let mut cutting: Vec<&Host> = host
            .openings
            .iter()
            .filter(|o| o.result(&by_kernel))
            .collect();
        cutting.sort_by_key(|o| &o.path);
        let want = cutting.iter().map(|o| o.entry(&nodes));
        let want = want.collect::<Result<Vec<Value>, String>>()?;
        let same = match record.get("cuts") {
            Some(stamp) => !want.is_empty() && value(stamp) == value(&json!(want)),
            None => want.is_empty(),
        };
        if !same {
            let stamp = &record["cuts"];
            return Err(format!("the stamp of {path} is {stamp}, not {want:?}").into());
        }
        let voids = host.voids(&by_kernel);
        let uncut = Solid::block([0.0; 3], host.size);
        let body = mesh_of(&nodes, path, "Body");
        compare(&body, &[uncut], &voids, random).map_err(|why| format!("{path}: {why}"))?;
        counts[0] += usize::from(!cutting.is_empty());
        counts[2] += usize::from(!cutting.is_empty() && *path != wall.path);
    }
    match by_kernel.is_empty() {
        true => Ok(counts),
        false => Err(Failed::Refused(format!("{by_kernel:?}"))),
    }
}

/// The scenes of the fixed seed that the kernel refuses (README.md, What the kernel refuses). The list may only get shorter.
const REFUSED: [u64; 50] = [
    0, 2, 21, 34, 44, 48, 54, 55, 60, 61, 65, 77, 81, 83, 93, 101, 107, 108, 111, 113, 117, 120,
    129, 134, 135, 143, 145, 153, 155, 159, 161, 162, 163, 174, 176, 187, 195, 198, 204, 213, 225,
    228, 230, 242, 249, 256, 259, 264, 276, 290,
];

#[test]
fn random_files_hold_what_their_stamps_say() {
    let seen = scenes(300, &REFUSED, scene);
    let [cut, refused, inner] =
        [0, 1, 2].map(|k| seen.iter().map(|counts| counts[k]).sum::<usize>());
    println!("{cut} hosts cut, {inner} of them in another, and {refused} refused");
    if seen.len() == 300 - REFUSED.len() {
        assert!(cut > 200 && inner > 50 && refused > 50);
    }
}
