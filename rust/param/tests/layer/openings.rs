// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The authored examples in one wall. All lengths below are metres.
use super::*;

const DOOR: &str = include_str!("../../../../docs/examples/interior-door.json");
const WINDOW: &str = include_str!("../../../../docs/examples/casement-window.json");
const CATALOG: &str = include_str!("../../../../docs/examples/interior-door-catalog.json");

fn products(hand: &str, place: &str, cut: f64) -> Value {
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
    let door_xform = match place {
        "normal" => "[[1,0,0,0],[0,1,0,0],[0,0,1,0],[1,0,0,1]]",
        "turned" => "[[-1,0,0,0],[0,-1,0,0],[0,0,1,0],[1.985,0.3,0,1]]",
        other => panic!("unexpected placement {other}"),
    };
    let occurrences = format!(
        r#"
      {{"path":"door","type":"door-type",
       "attributes":{{"usd::xformop":{{"transform":{door_xform}}}}}}},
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
    let name = format!("openings-{hand}-{place}-{cut}");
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

fn matrix(node: &Value) -> [[f64; 4]; 4] {
    let rows = items(Some(member(
        node,
        &["attributes", "usd::xformop", "transform"],
    )));
    std::array::from_fn(|r| {
        let cols = items(Some(&rows[r]));
        std::array::from_fn(|c| common::number(&cols[c]))
    })
}

fn apply(m: [[f64; 4]; 4], p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| m[3][k] + p[0] * m[0][k] + p[1] * m[1][k] + p[2] * m[2][k])
}

fn assert_near<const N: usize>(actual: [f64; N], expected: [f64; N], tol: f64, label: &str) {
    for (i, (a, e)) in actual.into_iter().zip(expected).enumerate() {
        assert!((a - e).abs() <= tol, "{label}[{i}]: expected {e}, got {a}");
    }
}

#[test]
fn both_hands_and_both_placements() {
    for hand in ["left", "right"] {
        for place in ["normal", "turned"] {
            let file = products(hand, place, 1.4);
            let all = nodes(&file);
            let op_type = text(member(
                all["door-type"],
                &["attributes", "ifcxparam::ifc", "type", "OperationType"],
            ));
            let expected_op = if hand == "left" {
                "SINGLE_SWING_LEFT"
            } else {
                "SINGLE_SWING_RIGHT"
            };
            assert_eq!(op_type, expected_op);

            let door_m = matrix(all["door"]);
            let jambs = curves(&file, "door", "frame.cut");
            assert_eq!(canon(member(&jambs, &["curveVertexCounts"])), "[5,5]");
            assert_eq!(points(&jambs)[5][0], 0.985);

            // Independently calculated storey coordinates (wall sits at storey origin) for hinge, free jamb, leaf tip and handles.
            let (hinge_s, free_s, tip_s, handle_int_s, handle_ext_s) = match (place, hand) {
                ("normal", "left") => (
                    [1.05, 0.3],
                    [1.935, 0.3],
                    [1.05, 1.185],
                    [1.865, 0.3, 1.05],
                    [1.865, 0.26, 1.05],
                ),
                ("normal", "right") => (
                    [1.935, 0.3],
                    [1.05, 0.3],
                    [1.935, 1.185],
                    [1.12, 0.3, 1.05],
                    [1.12, 0.26, 1.05],
                ),
                ("turned", "left") => (
                    [1.935, 0.0],
                    [1.05, 0.0],
                    [1.935, -0.885],
                    [1.12, 0.0, 1.05],
                    [1.12, 0.04, 1.05],
                ),
                ("turned", "right") => (
                    [1.05, 0.0],
                    [1.935, 0.0],
                    [1.05, -0.885],
                    [1.865, 0.0, 1.05],
                    [1.865, 0.04, 1.05],
                ),
                _ => unreachable!(),
            };
            let to_storey_2d = |p: [f64; 2]| {
                let s = apply(door_m, [p[0], p[1], 0.0]);
                [s[0], s[1]]
            };
            let leaf: Vec<_> = points(&curves(&file, "door", "door-leaf.projection"))
                .into_iter()
                .map(to_storey_2d)
                .collect();
            assert_eq!(leaf.len(), 2);
            assert_near(leaf[0], hinge_s, 1e-6, "door hinge");
            assert_near(leaf[1], tip_s, 1e-6, "door leaf tip");

            let arc: Vec<_> = points(&curves(&file, "door", "door-swing.projection"))
                .into_iter()
                .map(to_storey_2d)
                .collect();
            let endpoints = if hand == "left" {
                [free_s, tip_s]
            } else {
                [tip_s, free_s]
            };
            assert_eq!(arc.len(), 9);
            assert_near(arc[0], endpoints[0], 1e-6, "door arc start");
            assert_near(arc[8], endpoints[1], 1e-6, "door arc end");

            for (child_name, want_s) in [("handleInt", handle_int_s), ("handleExt", handle_ext_s)] {
                let child_path = text(member(all["door"], &["children", child_name]));
                let child_m = matrix(all[child_path]);
                let got_s = apply(door_m, [child_m[3][0], child_m[3][1], child_m[3][2]]);
                assert_near(got_s, want_s, 1e-9, child_name);
            }

            let frame = curves(&file, "window", "frame.cut");
            assert_eq!(canon(member(&frame, &["curveVertexCounts"])), "[5,5,5,5]");
            assert_eq!(
                points(&curves(&file, "window", "glazing.cut")),
                [[0.12, 0.15], [0.78, 0.15]]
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

            let win_m = matrix(all["window"]);
            let wh_path = text(member(all["window"], &["children", "handle:sash1"]));
            let wh_m = matrix(all[wh_path]);
            let wh_s = apply(win_m, [wh_m[3][0], wh_m[3][1], wh_m[3][2]]);
            let want_wh = if hand == "left" {
                [3.81, 0.175, 1.5]
            } else {
                [3.09, 0.175, 1.5]
            };
            assert_near(wh_s, want_wh, 1e-9, "window handle:sash1");
        }
    }
}

#[test]
fn the_view_cut_changes_the_plan_only() {
    let mut body = None;
    for (cut, role, counts) in [
        (0.004, "overhead.projection", "[5]"),
        (0.8, "overhead.projection", "[5]"),
        (0.93, "frame.cut", "[5]"),
        (0.96, "frame.cut", "[5]"),
        (1.02, "frame.cut", "[5,5,5]"),
        (1.3, "glazing.cut", "[2]"),
        (1.98, "frame.cut", "[5,5,5]"),
        (2.04, "frame.cut", "[5]"),
        (2.06, "frame.cut", "[5]"),
        (2.08, "frame.cut", "[5]"),
        (2.2, "projection.projection", "[5]"),
    ] {
        let file = products("left", "normal", cut);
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
        assert_eq!(canon(member(&runs, &["curveVertexCounts"])), counts);
        assert_eq!(
            get(children, "FootPrint@PLAN_VIEW.glazing.cut").is_some(),
            role == "glazing.cut"
        );

        let door_children = member(all["door"], &["children"]);
        if cut == 0.004 {
            // Undercut region: jambs cut, leaf starts above the plane.
            let jambs = curves(&file, "door", "frame.cut");
            assert_eq!(canon(member(&jambs, &["curveVertexCounts"])), "[5,5]");
            assert!(get(door_children, "FootPrint@PLAN_VIEW.door-leaf.projection").is_none());
            assert!(get(door_children, "FootPrint@PLAN_VIEW.door-swing.projection").is_none());
        } else if cut == 2.06 || cut == 2.08 {
            // Solid head (including its lower edge at 2.06 m): one closed rectangle, no jambs or leaf.
            let head = curves(&file, "door", "frame.cut");
            assert_eq!(canon(member(&head, &["curveVertexCounts"])), "[5]");
            assert_eq!(
                points(&head),
                [
                    [0.0, 0.0],
                    [0.985, 0.0],
                    [0.985, 0.3],
                    [0.0, 0.3],
                    [0.0, 0.0]
                ]
            );
            assert!(get(door_children, "FootPrint@PLAN_VIEW.door-leaf.projection").is_none());
            assert!(get(door_children, "FootPrint@PLAN_VIEW.door-swing.projection").is_none());
        } else if cut == 2.2 {
            assert!(get(door_children, "FootPrint@PLAN_VIEW.frame.cut").is_none());
        } else {
            assert!(get(door_children, "FootPrint@PLAN_VIEW.door-leaf.projection").is_some());
            assert!(get(door_children, "FootPrint@PLAN_VIEW.door-swing.projection").is_some());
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

#[test]
fn instance_scoped_enum_and_mirror_in_y() {
    let source = r#"{
      "form": "source", "kind": "definition",
      "id": "example.org/test/mirror-y", "version": "1.0.0",
      "language": "ifcx-param/1.1", "class": "IfcBuildingElementProxy",
      "manufacturer": "Example Ltd", "uri": "https://example.org/test/mirror-y.json",
      "enums": { "Face": ["front", "back"] },
      "inputs": {
        "face": { "type": { "enum": "Face" }, "default": { "enum": "Face", "member": "front" }, "scope": "instance" }
      },
      "representations": [
        { "identifier": "Body", "ops": [
          { "id": "slab", "op": "block", "emit": false,
            "x": ["= 0 m", "= 0.2 m"], "y": ["= 0.2 m", "= 0.3 m"], "z": ["= 0 m", "= 1 m"] },
          { "id": "placed", "op": "switch", "on": "= face", "cases": {
            "front": { "op": "place", "of": ["slab"] },
            "back": { "op": "mirror", "plane": { "y": "= 0.15 m" }, "of": ["slab"] }
          } }
        ] },
        { "identifier": "FootPrint", "targetView": "PLAN_VIEW", "ops": [
          { "id": "mark", "op": "group", "emit": false, "ops": [
            { "id": "seg", "op": "line", "class": "projection", "style": "swing",
              "from": ["= 0 m", "= 0.3 m"], "to": ["= 0 m", "= 1.3 m"] },
            { "id": "turn", "op": "arc", "class": "projection", "style": "swing",
              "center": ["= 0 m", "= 0.3 m"], "radius": "= 1 m",
              "start": "= 0 deg", "end": "= 90 deg" }
          ] },
          { "id": "planPlaced", "op": "switch", "on": "= face", "cases": {
            "front": { "op": "place", "of": ["mark"] },
            "back": { "op": "mirror", "plane": { "y": "= 0.15 m" }, "of": ["mark"] }
          } }
        ] }
      ]
    }"#;
    let canonical = Document::load(source).unwrap().canonical().to_string();
    let bundle = Bundle::of(&[&canonical]);
    let def_digest = digest(canonical.as_bytes());
    let types = format!(
        r#"{{"path":"item-type","name":"Item","ref":{{"definition":"example.org/test/mirror-y@1.0.0","digest":"{def_digest}"}}}}"#
    );
    let face_key = "ifcxparam::value::org.example::test.mirror-y::face";
    for (face, want_line, want_arc, want_y) in [
        (
            "front",
            [[0.0, 0.3], [0.0, 1.3]],
            [[1.0, 0.3], [0.0, 1.3]],
            (0.2, 0.3),
        ),
        (
            "back",
            [[0.0, 0.0], [0.0, -1.0]],
            [[0.0, -1.0], [1.0, 0.0]],
            (0.0, 0.1),
        ),
    ] {
        let occurrence =
            format!(r#"{{"path":"window","type":"item-type","values":{{"face":"{face}"}}}}"#);
        let Value::Object(mut scene) = input(&types, &occurrence) else {
            unreachable!()
        };
        scene.insert(
            "bakeProfile".into(),
            json(r#"{"representations":["Body","FootPrint"]}"#),
        );
        let (file, issues) = written("", &Value::Object(scene), &bundle);
        assert_eq!(codes(&issues), "");
        let all = nodes(&file);
        assert!(!has(all["item-type"], face_key));
        assert_eq!(text(member(all["window"], &["attributes", face_key])), face);
        let pts = points(&curves(&file, "window", "swing.projection"));
        assert_eq!(pts[..2], want_line);
        assert_eq!([pts[2], pts[10]], want_arc);
        let body = all[text(member(all["window"], &["children", "Body"]))];
        let ys: Vec<f64> = items(Some(member(
            body,
            &["attributes", "usd::usdgeom::mesh", "points"],
        )))
        .iter()
        .map(|p| common::number(&items(Some(p))[1]))
        .collect();
        let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
        let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert_near([min_y, max_y], [want_y.0, want_y.1], 1e-6, face);
    }
}
