use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn main() {
    build_timezone_index();
    println!("cargo:rerun-if-changed=windows.rc");
    println!("cargo:rerun-if-changed=assets/icons/app.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("windows.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embed the Windows application icon");
    }
}

fn build_timezone_index() {
    const SOURCE: &str = "assets/data/birthplace-timezones.json";
    println!("cargo:rerun-if-changed={SOURCE}");
    let source = fs::read(SOURCE).expect("read birthplace time zones");
    let zones: BTreeMap<String, Vec<String>> =
        serde_json::from_slice(&source).expect("parse birthplace time zones");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build output directory"));
    let mut index = fst::MapBuilder::new(std::io::BufWriter::new(
        fs::File::create(out.join("birthplace-zones.fst")).unwrap(),
    ))
    .expect("create birthplace time zone index");
    let mut group_ids = BTreeMap::new();
    let mut groups = Vec::new();
    for (place, choices) in &zones {
        let group = *group_ids.entry(choices).or_insert_with(|| {
            let next = groups.len() as u64;
            groups.push(choices);
            next
        });
        index
            .insert(place, group)
            .expect("index birthplace time zones");
    }
    index.finish().expect("write birthplace time zone index");
    fs::write(
        out.join("birthplace-zone-groups.json"),
        serde_json::to_vec(&groups).unwrap(),
    )
    .expect("write birthplace time zone groups");
}
