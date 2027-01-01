//! Takes what the assets declare and the game reads as code: how far ahead
//! of the player's feet each gather lands its work, from what the player's
//! clips declare (`gathering::CHOP_REACH` and the rest), and every den
//! model's pieces, from their nodes (`den::MODELS`), so a model
//! re-exported moves them on the next build; and the kit, every set and
//! piece worn or wielded and what each colouring makes of it, from the table
//! beside the models (`kit::SETS`, `kit::PIECES`); and every people a
//! character may be of and the looks each may have, from the table beside
//! the bodies (`look::PEOPLES`); and the waterline each
//! body floats at, from what its swim and tread declare (`body::WATERLINES`);
//! and the tile each seed of a model is entered from, from what its
//! scenes declare (`building::DOORS`).

use std::{env, fs, path::Path};

const CLIPS: &str = "../../assets/actors/player-basic.glb";
const MODELS: &str = "../../assets/models";
const ACTORS: &str = "../../assets/actors";

/// A GLB's JSON chunk: it follows a 12-byte header and its own length and
/// type.
fn gltf(path: &str) -> serde_json::Value {
    println!("cargo:rerun-if-changed={path}");
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("{path}: {error}; the assets submodule must be checked out"));
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + length]).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// Every vertex of the meshes of the GLB at `path`, as it is modelled.
fn vertices(path: &str, json: &serde_json::Value) -> Vec<[f32; 3]> {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let blob = &bytes[20 + u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize + 8..];
    let at = |of: &serde_json::Value, what: &str| of[what].as_u64().unwrap_or(0) as usize;
    json["meshes"].as_array().unwrap_or_else(|| panic!("{path}: no mesh"))
        .iter()
        .flat_map(|mesh| mesh["primitives"].as_array().expect("a mesh's primitives"))
        .flat_map(|primitive| {
            let of = &json["accessors"][at(&primitive["attributes"], "POSITION")];
            let view = &json["bufferViews"][at(of, "bufferView")];
            let (start, stride) = (at(view, "byteOffset") + at(of, "byteOffset"), at(view, "byteStride").max(12));
            (0..at(of, "count")).map(move |n| std::array::from_fn(|k| {
                let from = start + n * stride + 4 * k;
                f32::from_le_bytes(blob[from..from + 4].try_into().unwrap())
            }))
        })
        .collect()
}

fn reaches() -> String {
    let json = gltf(CLIPS);
    let declared = json["nodes"].as_array().expect("nodes").iter()
        .find_map(|node| node["extras"].get("animgen"))
        .expect("the armature node's animgen extras");
    let reach = |clip: &str| declared[clip]["reach"].as_f64().unwrap_or_else(|| panic!("{CLIPS}: {clip} declares no reach")) as f32;
    format!(
        "pub const CHOP_REACH: f32 = {:?};
pub const MINE_REACH: f32 = {:?};
pub const PICKUP_REACH: f32 = {:?};
",
        reach("chop"), reach("mine"), reach("pickup"),
    )
}

/// The pieces of each scene of the den model at `path`, as Rust.
fn scenes(path: &str) -> String {
    let json = gltf(path);
    let nodes = json["nodes"].as_array().expect("nodes");
    let mut out = String::from("&[");
    for scene in json["scenes"].as_array().expect("scenes") {
        out.push_str("&[");
        for index in scene["nodes"].as_array().expect("a scene's nodes") {
            let index = index.as_u64().unwrap() as usize;
            let node = &nodes[index];
            let name = node["name"].as_str().unwrap_or("?");
            let mesh = node["mesh"].as_u64().unwrap_or_else(|| panic!("{path}: `{name}` has no mesh"));
            let number = |value: &serde_json::Value| value.as_f64().unwrap_or(0.0) as f32;
            let at = &node["translation"];
            let (x, z) = (number(&at[0]), number(&at[2]));
            // Turned about the vertical only: its quaternion's y and w
            let turn = &node["rotation"];
            let yaw = if turn.is_array() { 2.0 * number(&turn[1]).atan2(number(&turn[3])) } else { 0.0 };
            let extras = &node["extras"];
            let lies = match extras["ground"].as_str() {
                Some("lie") => true,
                Some("stand") => false,
                _ => panic!("{path}: `{name}` says neither that it lies nor that it stands"),
            };
            let slope = extras["slope"].as_f64().unwrap_or_else(|| panic!("{path}: `{name}` names no slope")) as f32;
            let solid: Vec<f32> = extras["solid"].as_array().map_or(Vec::new(), |run| run.iter().map(number).collect());
            assert!(solid.len() % 4 == 0, "{path}: `{name}`'s solid is not a run of fours");
            let circles: Vec<String> = solid.chunks(4).map(|c| format!("[{:?}, {:?}, {:?}, {:?}]", c[0], c[1], c[2], c[3])).collect();
            out.push_str(&format!(
                "Piece {{ mesh: {mesh}, at: [{x:?}, {z:?}], yaw: {yaw:?}, lies: {lies}, slope: {slope:?}, solid: &[{}] }},",
                circles.join(", "),
            ));
        }
        out.push_str("],");
    }
    out.push(']');
    out
}

fn dens() -> String {
    println!("cargo:rerun-if-changed={MODELS}");
    let mut stems: Vec<String> = fs::read_dir(MODELS)
        .unwrap_or_else(|error| panic!("{MODELS}: {error}; the assets submodule must be checked out"))
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            Some(name.strip_prefix("den-")?.strip_suffix("-active.glb")?.to_string())
        })
        .collect();
    stems.sort();
    let mut out = String::from("pub static MODELS: &[Model] = &[\n");
    for stem in stems {
        out.push_str(&format!(
            "    Model {{ stem: {stem:?}, active: {}, cleared: {} }},\n",
            scenes(&format!("{MODELS}/den-{stem}-active.glb")),
            scenes(&format!("{MODELS}/den-{stem}-cleared.glb")),
        ));
    }
    out.push_str("];\n");
    out
}

/// Every model that says where it is entered, by the name it is filed
/// under, with the tile each of its seeds opens on, in the order of its
/// scenes: the `door` its scene's first node declares.
fn doors() -> String {
    println!("cargo:rerun-if-changed={MODELS}");
    let mut stems: Vec<String> = fs::read_dir(MODELS)
        .unwrap_or_else(|error| panic!("{MODELS}: {error}; the assets submodule must be checked out"))
        .filter_map(|entry| Some(entry.ok()?.file_name().into_string().ok()?.strip_suffix(".glb")?.to_string()))
        .collect();
    stems.sort();
    let mut out = String::from("pub static DOORS: &[(&str, &[(i32, i32)])] = &[\n");
    for stem in stems {
        let json = gltf(&format!("{MODELS}/{stem}.glb"));
        let nodes = json["nodes"].as_array().expect("nodes");
        let declared: Vec<Option<(i64, i64)>> = json["scenes"]
            .as_array()
            .expect("scenes")
            .iter()
            .map(|scene| {
                let door = &nodes[scene["nodes"][0].as_u64()? as usize]["extras"]["door"];
                Some((door[0].as_i64()?, door[1].as_i64()?))
            })
            .collect();
        if declared.iter().all(Option::is_none) {
            continue;
        }
        let each: Vec<String> = declared.iter().map(|door| door.map(|(q, r)| format!("({q}, {r})")).unwrap_or_else(|| panic!("{stem}: a seed of it declares no door"))).collect();
        out.push_str(&format!("    ({stem:?}, &[{}]),\n", each.join(", ")));
    }
    out.push_str("];\n");
    out
}

/// `kebab-case` as the variant it names: `main-hand` is `MainHand`.
fn variant(name: &str) -> String {
    name.split('-').map(|word| word[..1].to_uppercase() + &word[1..]).collect()
}

/// The kit as Rust: its materials, every set with each of its
/// colourings, a colour to each material in that order, and every piece
/// with its set, its slots and its shapes.
fn kit() -> String {
    let path = format!("{MODELS}/kit.json");
    println!("cargo:rerun-if-changed={path}");
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}; the assets submodule must be checked out"));
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"));
    let sets = json["sets"].as_array().expect("sets");
    let materials: Vec<&str> = json["materials"].as_array().expect("materials").iter().map(|name| name.as_str().expect("a material's name")).collect();
    let mut out = format!(
        "/// Every material a piece's faces take, by the name its glTF gives it,\n\
         /// in the order an icon numbers them.\n\
         pub const MATERIALS: [&str; {}] = {materials:?};\npub static SETS: &[Set] = &[\n",
        materials.len(),
    );
    for set in sets {
        let colourings: Vec<String> = set["colourings"].as_array().expect("a set's colourings").iter()
            .map(|colouring| {
                let colours: Vec<String> = colouring.as_array().expect("a colouring's colours").iter()
                    .map(|rgb| {
                        let v = |k: usize| rgb[k].as_f64().unwrap_or_else(|| panic!("{path}: {rgb} is no colour")) as f32;
                        format!("[{:?}, {:?}, {:?}]", v(0), v(1), v(2))
                    })
                    .collect();
                format!("[{}]", colours.join(", "))
            })
            .collect();
        out.push_str(&format!(
            "    Set {{ name: {:?}, kind: Kind::{}, cuts: &{:?}, colourings: &[{}] }},\n",
            set["name"].as_str().expect("a set's name"),
            variant(set["kind"].as_str().expect("a set's kind")),
            set["cuts"].as_array().map_or(Vec::new(), |cuts| cuts.iter().map(|cut| cut.as_str().expect("a cut's name")).collect::<Vec<_>>()),
            colourings.join(", "),
        ));
    }
    out.push_str("];\npub static PIECES: &[Piece] = &[\n");
    let mut numbers = std::collections::HashSet::new();
    for piece in json["pieces"].as_array().expect("pieces") {
        let name = piece["name"].as_str().expect("a piece's name");
        let id = piece["id"].as_u64().unwrap_or_else(|| panic!("{path}: {name} has no number"));
        assert!(numbers.insert(id), "{path}: {name} has another piece's number, {id}");
        let of =piece["set"].as_str().expect("a piece's set");
        let set = sets.iter().position(|s| s["name"] == of).unwrap_or_else(|| panic!("{path}: {name} is of no set, `{of}`"));
        let fills: Vec<String> = piece["fills"].as_array().expect("a piece's slots").iter()
            .map(|slot| format!("Slot::{}", variant(slot.as_str().expect("a slot's name"))))
            .collect();
        let wearers: Vec<String> = piece["wearers"].as_array().expect("a piece's wearers").iter()
            .map(|actor| format!("{:?}", actor.as_str().expect("a wearer's name")))
            .collect();
        out.push_str(&format!(
            "    Piece {{ id: {id}, name: {name:?}, set: {set}, fills: &[{}], shapes: {}, wearers: &[{}], shuts: {} }},\n",
            fills.join(", "),
            piece["shapes"].as_u64().expect("a piece's shapes"),
            wearers.join(", "),
            piece["shuts"].as_bool().unwrap_or(false),
        ));
    }
    out.push_str("];\n");
    out
}

/// The looks as Rust: every people with its body, and each skin, eye
/// colour, hair colour, face, build and slider it may have by the number
/// a store keeps it by, and its hair and beards by piece.
fn looks() -> String {
    let path = format!("{ACTORS}/looks.json");
    println!("cargo:rerun-if-changed={path}");
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}; the assets submodule must be checked out"));
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"));
    let list = |of: &serde_json::Value, what: &str| -> Vec<serde_json::Value> {
        of[what].as_array().unwrap_or_else(|| panic!("{path}: a people has no list of {what}")).clone()
    };
    // Each entry of a list by its own number, which no other of the list has
    let numbered = |of: &serde_json::Value, what: &str| -> Vec<(u64, serde_json::Value)> {
        let mut given = std::collections::HashSet::new();
        list(of, what)
            .into_iter()
            .map(|entry| {
                let id = entry["id"].as_u64().filter(|&id| id > 0 && id <= u8::MAX as u64).unwrap_or_else(|| panic!("{path}: one of {what} has no number from 1 to 255"));
                assert!(given.insert(id), "{path}: two of {what} are number {id}");
                (id, entry)
            })
            .collect()
    };
    let tints = |of: &serde_json::Value, what: &str| -> String {
        let each: Vec<String> = numbered(of, what)
            .iter()
            .map(|(id, entry)| {
                let colours: Vec<String> = entry["colours"].as_object().expect("a tint's colours").iter()
                    .map(|(name, rgb)| {
                        let v = |k: usize| rgb[k].as_f64().unwrap_or_else(|| panic!("{path}: {name} is no colour")) as f32;
                        format!("({name:?}, [{:?}, {:?}, {:?}])", v(0), v(1), v(2))
                    })
                    .collect();
                format!("Tint {{ id: {id}, colours: &[{}] }}", colours.join(", "))
            })
            .collect();
        format!("&[{}]", each.join(", "))
    };
    let targets = |of: &serde_json::Value| -> String {
        let each: Vec<String> = of["targets"].as_object().unwrap_or_else(|| panic!("{path}: {of} does not say what it stands")).iter()
            .map(|(name, by)| format!("({name:?}, {:?})", by.as_f64().unwrap_or_else(|| panic!("{path}: {name} is no number")) as f32))
            .collect();
        format!("&[{}]", each.join(", "))
    };
    let shapes = |of: &serde_json::Value, what: &str| -> String {
        let each: Vec<String> = numbered(of, what).iter().map(|(id, entry)| format!("Shape {{ id: {id}, morph: {:?}, targets: {} }}", entry["morph"].as_str(), targets(entry))).collect();
        format!("&[{}]", each.join(", "))
    };
    let names = |of: &serde_json::Value, what: &str| -> String {
        let each: Vec<String> = list(of, what).iter().map(|name| format!("{:?}", name.as_str().expect("a piece's name"))).collect();
        format!("&[{}]", each.join(", "))
    };
    let mut out = String::from("pub static PEOPLES: &[People] = &[\n");
    let mut most = 0;
    for (id, people) in numbered(&json, "peoples") {
        let sliders = numbered(&people, "sliders");
        most = most.max(sliders.len());
        let sliders: Vec<String> = sliders
            .iter()
            .map(|(id, entry)| {
                format!(
                    "Slider {{ id: {id}, part: Part::{}, morph: {:?}, targets: {} }}",
                    variant(entry["part"].as_str().expect("a slider's part")),
                    entry["morph"].as_str().expect("a slider's morph"),
                    targets(entry),
                )
            })
            .collect();
        out.push_str(&format!(
            "    People {{ id: {id}, name: {:?}, body: {:?}, cut: {:?}, targets: {}, skins: {}, irises: {}, dyes: {}, inks: {}, faces: {}, builds: {}, sliders: &[{}], hair: {}, beards: {}, tails: {}, markings: {} }},\n",
            people["name"].as_str().expect("a people's name"),
            people["body"].as_str().expect("a people's body"),
            people["cut"].as_str().expect("the body a people's pieces are cut for"),
            targets(&people),
            tints(&people, "skins"),
            tints(&people, "irises"),
            tints(&people, "dyes"),
            tints(&people, "inks"),
            shapes(&people, "faces"),
            shapes(&people, "builds"),
            sliders.join(", "),
            names(&people, "hair"),
            names(&people, "beards"),
            names(&people, "tails"),
            names(&people, "markings"),
        ));
    }
    out.push_str("];\n");
    out.push_str(&format!("/// The most sliders any people has.\npub const SLIDERS: usize = {most};\n"));
    out
}

/// Every body as its rig ships, by the rig's stem.
fn bodies() -> Vec<(String, serde_json::Value)> {
    println!("cargo:rerun-if-changed={ACTORS}");
    let mut bodies: Vec<(String, serde_json::Value)> = fs::read_dir(ACTORS)
        .unwrap_or_else(|error| panic!("{ACTORS}: {error}; the assets submodule must be checked out"))
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let stem = name.strip_suffix("-basic.glb")?.to_string();
            Some((stem, gltf(&format!("{ACTORS}/{name}"))))
        })
        .collect();
    bodies.sort_by(|a, b| a.0.cmp(&b.0));
    bodies
}

/// How many times as large as it is modelled the body `stem` stands: the
/// scale of its rig's root, which every length in its file is read times.
fn size(stem: &str, json: &serde_json::Value) -> f64 {
    let root = json["nodes"].as_array().and_then(|nodes| nodes.iter().find(|node| node["name"] == stem)).unwrap_or_else(|| panic!("{stem}: no root of its name"));
    root["scale"][1].as_f64().unwrap_or(1.0)
}

/// Every body's height, by the stem of its rig: how far the highest point
/// of its mesh stands over its root.
fn heights(bodies: &[(String, serde_json::Value)]) -> String {
    let entries: Vec<String> = bodies
        .iter()
        .map(|(stem, json)| {
            let meshes = json["meshes"].as_array().unwrap_or_else(|| panic!("{stem}: no mesh"));
            let height = meshes
                .iter()
                .flat_map(|mesh| mesh["primitives"].as_array().expect("a mesh's primitives"))
                .filter_map(|primitive| json["accessors"][primitive["attributes"]["POSITION"].as_u64()? as usize]["max"][1].as_f64())
                .fold(0.0, f64::max);
            let height = (height * size(stem, json)) as f32;
            assert!(height > 0.0, "{stem}: its mesh says nothing of how high it stands");
            format!("({stem:?}, {height:?})")
        })
        .collect();
    format!("pub static HEIGHTS: &[(&str, f32)] = &[{}];\n", entries.join(", "))
}

/// How each body that goes on four legs, those with a forefoot, is laid out
/// along its trunk, by the stem of its rig: how far its mesh reaches ahead
/// of its root, how far behind that its hips and its rear end are, and how
/// far its joints say they turn between them, in radians.
fn frames(bodies: &[(String, serde_json::Value)]) -> String {
    let entries: Vec<String> = bodies
        .iter()
        .filter_map(|(stem, json)| {
            let nodes = json["nodes"].as_array()?;
            let node = |name: &str| nodes.iter().find(|node| node["name"] == name);
            node("footF.L")?;
            let ends = |end: &'static str| json["meshes"].as_array().unwrap_or_else(|| panic!("{stem}: no mesh"))
                .iter()
                .flat_map(|mesh| mesh["primitives"].as_array().expect("a mesh's primitives"))
                .filter_map(move |primitive| json["accessors"][primitive["attributes"]["POSITION"].as_u64()? as usize][end][2].as_f64());
            let hips = node("pelvis").and_then(|node| node["translation"][2].as_f64()).unwrap_or_else(|| panic!("{stem}: no pelvis"));
            let [ahead, hips, behind] = [-ends("min").fold(0.0, f64::min), hips, ends("max").fold(0.0, f64::max)].map(|far| (far * size(stem, json)) as f32);
            let turns = node(stem).and_then(|root| root["extras"]["turns"].as_object()).unwrap_or_else(|| panic!("{stem}: its file does not say how far it bends"));
            let bends = turns.values().filter_map(|turn| turn.as_f64()).sum::<f64>().to_radians() as f32;
            Some(format!("({stem:?}, [{ahead:?}, {hips:?}, {behind:?}, {bends:?}])"))
        })
        .collect();
    format!("pub static FRAMES: &[(&str, [f32; 4])] = &[{}];\n", entries.join(", "))
}

/// Half the width of every body, by the stem of its rig, as its mesh has it:
/// on four legs its trunk's, over its knees, and on two its legs', since it
/// is modelled with its arms out.
fn half_widths(bodies: &[(String, serde_json::Value)]) -> String {
    let entries: Vec<String> = bodies
        .iter()
        .map(|(stem, json)| {
            let mesh = vertices(&format!("{ACTORS}/{stem}-basic.glb"), json);
            let knees = 0.35 * mesh.iter().map(|at| at[1]).fold(0.0, f32::max);
            let four = json["nodes"].as_array().is_some_and(|nodes| nodes.iter().any(|node| node["name"] == "footF.L"));
            let half = mesh.iter().filter(|at| (at[1] > knees) == four).map(|at| at[0].abs()).fold(0.0, f32::max) * size(stem, json) as f32;
            format!("({stem:?}, {half:?})")
        })
        .collect();
    format!("pub static HALF_WIDTHS: &[(&str, f32)] = &[{}];\n", entries.join(", "))
}

/// Every body's waterline, by the stem of its rig: the height of the water
/// over its root as its swim and its tread float it, which the two must
/// agree on. A body whose asset declares neither is left out.
fn waterlines(bodies: &[(String, serde_json::Value)]) -> String {
    let lines: Vec<(&String, f32)> = bodies
        .iter()
        .filter_map(|(stem, json)| {
            let declared = json["nodes"].as_array()?.iter().find_map(|node| node["extras"].get("animgen"))?.clone();
            let lines: Vec<f32> = ["swim", "tread"].iter()
                .filter_map(|clip| declared.get(*clip))
                .map(|clip| clip["waterline"].as_f64().unwrap_or_else(|| panic!("{stem}: a water clip declares no waterline")) as f32)
                .collect();
            let &first = lines.first()?;
            assert!(lines.iter().all(|&line| line == first), "{stem}: its swim and its tread float it at different waterlines");
            Some((stem, first * size(stem, json) as f32))
        })
        .collect();
    let entries: Vec<String> = lines.iter().map(|(stem, line)| format!("({stem:?}, {line:?})")).collect();
    format!("pub static WATERLINES: &[(&str, f32)] = &[{}];
", entries.join(", "))
}

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let bodies = bodies();
    fs::write(Path::new(&out).join("bodies.rs"), waterlines(&bodies) + &heights(&bodies) + &half_widths(&bodies) + &frames(&bodies)).unwrap();
    fs::write(Path::new(&out).join("reaches.rs"), reaches()).unwrap();
    fs::write(Path::new(&out).join("dens.rs"), dens()).unwrap();
    fs::write(Path::new(&out).join("kit.rs"), kit()).unwrap();
    fs::write(Path::new(&out).join("doors.rs"), doors()).unwrap();
    fs::write(Path::new(&out).join("looks.rs"), looks()).unwrap();
}
