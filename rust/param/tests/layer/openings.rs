// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The authored examples in one wall. All lengths below are metres.
use super::*;

const DOOR: &str = include_str!("../../../../docs/examples/interior-door.json");
const WINDOW: &str = include_str!("../../../../docs/examples/casement-window.json");
const CATALOG: &str = include_str!("../../../../docs/examples/interior-door-catalog.json");

fn products(hand: &str, swing: &str, cut: f64) -> Value {
    let product = |source| {
        Document::load_with(source, &Bundle::of(&[HANDLE]))
            .unwrap_or_else(|e| panic!("{e:?}"))
            .canonical()
            .to_string()
    };
    let (door, window, wall) = (product(DOOR), product(WINDOW), wall());
    let bundle = Bundle::of(&[&door, &window, &wall, HANDLE, CATALOG]);
    let types = format!(
        r#"
      {{"path":"door-type","ref":{{"definition":"example.org/doors/single-leaf@1.0.0","digest":"{}"}},
       "row":"T0921","package":{{"package":"example.org/doors/single-leaf-catalog@2026.1.0","digest":"{}"}},
       "values":{{"hinge":"{hand}","frameMaterial":{{"ref":"steel"}},"leafMaterial":{{"ref":"wood"}}}}}},
      {{"path":"window-type","ref":{{"definition":"example.org/windows/casement@2.0.0","digest":"{}"}},
       "row":"W09H12","values":{{"opening":"{hand}","frameMaterial":{{"ref":"wood"}},"glazingMaterial":{{"ref":"glass"}}}}}}"#,
        digest(door.as_bytes()),
        digest(CATALOG.as_bytes()),
        digest(window.as_bytes())
    );
    let occurrences = format!(
        r#"
      {{"path":"door","type":"door-type","values":{{"swing":"{swing}"}},
       "attributes":{{"usd::xformop":{{"transform":[[1,0,0,0],[0,1,0,0],[0,0,1,0],[1,0,0,1]]}}}}}},
      {{"path":"window","type":"window-type",
       "attributes":{{"usd::xformop":{{"transform":[[1,0,0,0],[0,1,0,0],[0,0,1,0],[3,0,0.9,1]]}}}}}},
      {{"path":"wall","ref":{},"children":{{"Door":"door","Window":"window"}}}}"#,
        pin("wall", &wall)
    );
    let Value::Object(mut scene) = storey("IfcWall", &occurrences) else {
        unreachable!()
    };
    let base = input(&types, "");
    scene.insert("types".into(), member(&base, &["types"]).clone());
    let mut site = items(scene.get("nodes")).to_vec();
    // Drop the plain wall and its edge. Keep the storey's 3 m placement.
    site.pop();
    site[1] = without(&site[1], &["children", "Plain"]);
    site.extend_from_slice(&items(get(&base, "nodes"))[1..]);
    site.push(json(r#"{"path":"glass","attributes":{"bsi::ifc::material":{"code":"GLASS","uri":"https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/GLASS"}}}"#));
    scene.insert("nodes".into(), Value::Array(site));
    scene.insert(
        "bakeProfile".into(),
        object([
            ("representations", json(r#"["Body","FootPrint"]"#)),
            ("cutHeight", Value::Number(cut)),
        ]),
    );
    let Some(Value::Object(schemas)) = scene.get_mut("schemas") else {
        unreachable!()
    };
    schemas.insert(
        "bsi::ifc::material".into(),
        member(&base, &["schemas", "bsi::ifc::material"]).clone(),
    );
    schemas.insert(
        "bsi::ifc::prop::Height".into(),
        json(r#"{"value":{"dataType":"Real","quantityKind":"Length"}}"#),
    );
    let mut kernel = Boxes::default();
    let name = format!("openings-{hand}-{swing}-{cut}");
    let (file, issues) = written_by(&name, &Value::Object(scene), &bundle, &mut kernel);
    // Three handle uses keep the default steel URI.
    assert_eq!(issues.len(), 3, "{}", codes(&issues));
    assert!(
        issues
            .iter()
            .all(|i| i.diagnostic.message.contains("has the default material")),
        "{}",
        codes(&issues)
    );
    let all = nodes(&file);
    let cuts = member(all["wall"], &["attributes", "ifcxparam::derived", "cuts"]);
    assert_eq!(items(Some(cuts)).len(), 2);
    // Gross 5 x 3 x .3. The 10 mm reaches outside the wall remove no extra volume.
    let volume = |name: &str| volume_of(&file, "wall", name);
    assert!((volume("BodyBase") - 4.5).abs() < 1e-9);
    assert!((volume("Body") - (4.5 - 0.3 * (0.985 * 2.11 + 0.9 * 1.2))).abs() < 1e-9);
    file
}

fn curves(file: &Value, product: &str, suffix: &str) -> Value {
    let all = nodes(file);
    let name = format!("FootPrint@PLAN_VIEW.{suffix}");
    let child = text(member(all[product], &["children", &name]));
    member(all[child], &["attributes", "usd::usdgeom::basiscurves"]).clone()
}

fn points(curve: &Value) -> Vec<[f64; 2]> {
    items(get(curve, "points"))
        .iter()
        .map(|p| {
            let xyz = items(Some(p));
            assert_eq!(common::number(&xyz[2]), 0.0);
            [common::number(&xyz[0]), common::number(&xyz[1])]
        })
        .collect()
}

#[test]
fn both_hands_and_both_swings() {
    for (hand, x, other) in [("left", 0.05, 0.935), ("right", 0.935, 0.05)] {
        for (swing, y, tip) in [("inward", 0.3, 1.185), ("outward", 0.0, -0.885)] {
            let file = products(hand, swing, 1.4);
            let jambs = curves(&file, "door", "frame.cut");
            assert_eq!(canon(member(&jambs, &["curveVertexCounts"])), "[5,5]");
            assert_eq!(points(&jambs)[5][0], 0.985);
            let leaf = curves(&file, "door", "door-leaf.projection");
            assert_eq!(points(&leaf), [[x, y], [x, tip]]);
            let arc = points(&curves(&file, "door", "door-swing.projection"));
            let endpoints = if (hand == "right") ^ (swing == "outward") {
                [[x, tip], [other, y]]
            } else {
                [[other, y], [x, tip]]
            };
            assert_eq!(arc.len(), 9);
            assert_eq!([arc[0], arc[8]], endpoints);
            let frame = curves(&file, "window", "frame.cut");
            assert_eq!(canon(member(&frame, &["curveVertexCounts"])), "[5,5,5,5]");
            assert_eq!(
                points(&curves(&file, "window", "glazing.cut")),
                [[0.11, 0.15], [0.79, 0.15]]
            );
            let sash = curves(&file, "window", "window-swing.projection");
            assert_eq!(canon(member(&sash, &["curveVertexCounts"])), "[2,9]");
            let p = points(&sash);
            let (hinge, free) = if hand == "left" {
                (0.06, 0.84)
            } else {
                (0.84, 0.06)
            };
            assert_eq!(p[..2], [[hinge, 0.185], [hinge, 0.965]]);
            let ends = if hand == "left" {
                [[free, 0.185], p[1]]
            } else {
                [p[1], [free, 0.185]]
            };
            assert_eq!([p[2], p[10]], ends);
        }
    }
}

#[test]
fn the_view_cut_changes_the_plan_only() {
    let mut body = None;
    for (cut, role) in [
        (0.8, "overhead.projection"),
        (0.93, "frame.cut"),
        (1.3, "glazing.cut"),
        (2.2, "projection.projection"),
    ] {
        let file = products("left", "inward", cut);
        let all = nodes(&file);
        let children = member(all["window"], &["children"]);
        let stored: BTreeMap<_, _> = entries(Some(children))
            .into_iter()
            .filter(|(key, _)| key.starts_with("Body"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert!(!stored.is_empty());
        assert_eq!(body.get_or_insert_with(|| stored.clone()), &stored);
        let runs = curves(&file, "window", role);
        assert_eq!(
            canon(member(&runs, &["curveVertexCounts"])),
            if role == "glazing.cut" { "[2]" } else { "[5]" }
        );
        assert_eq!(
            get(children, "FootPrint@PLAN_VIEW.glazing.cut").is_some(),
            role == "glazing.cut"
        );
        if cut == 2.2 {
            assert!(get(
                member(all["door"], &["children"]),
                "FootPrint@PLAN_VIEW.frame.cut"
            )
            .is_none());
        }
    }
}

#[test]
fn cut_height_enters_the_window_plan_key_only() {
    use ifcx_param::definition::Context;
    let bundle = Bundle::of(&[HANDLE]);
    let doc = Document::load_with(WINDOW, &bundle).unwrap();
    let values =
        common::object(r#"{"frameMaterial":{"ref":"wood"},"glazingMaterial":{"ref":"glass"}}"#);
    let keys = |height| {
        let context = Context {
            cut_height: Some(height),
            bound: BTreeMap::from([
                ("host".into(), common::object(r#"{"thickness":0.3}"#)),
                (
                    "cut".into(),
                    BTreeMap::from([("height".into(), Value::Number(height - 0.9))]),
                ),
            ]),
            ..Context::default()
        };
        let result = doc
            .definition()
            .evaluate_in(
                &values,
                &["Body".into(), "FootPrint".into()],
                &context,
                &bundle,
            )
            .unwrap();
        ["Body", "FootPrint"].map(|key| result.body_key(key).unwrap().to_owned())
    };
    let [body, plan] = keys(0.8);
    let [other, glass] = keys(1.4);
    assert_eq!(body, other);
    assert_ne!(plan, glass);
}
