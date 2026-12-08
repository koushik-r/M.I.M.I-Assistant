use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_FILE: usize = 80 * 1024 * 1024;
const MAX_JSON: usize = 8 * 1024 * 1024;
const MAX_TRIANGLES: u64 = 400_000;
const MAX_TEXTURE: u32 = 4096;
const MAX_MODELS: usize = 30;
const BEGIN: &str = "######## MIMI COMPANIONS (one [companion] block per model; the models are in the companions folder) ########";
const END: &str = "######## END MIMI COMPANIONS ########";

#[derive(Clone, Serialize, Default, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub author: String,
    pub license: String,
    pub version: String,
    pub scale: f64,
    #[serde(rename = "offsetY")]
    pub offset_y: f64,
    pub bytes: u64,
}

#[derive(Default, Debug)]
pub struct Library {
    pub active: String,
    pub items: Vec<Item>,
}

fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r") }
fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' { out.push(c); continue; }
        match it.next() { Some('n') => out.push('\n'), Some('r') => out.push('\r'), Some(o) => out.push(o), None => out.push('\\') }
    }
    out
}

pub fn valid_id(id: &str) -> bool { !id.is_empty() && id.len() <= 24 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) }

impl Library {
    pub fn parse(text: &str) -> Library {
        let mut lib = Library::default();
        let mut cur: Option<Item> = None;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with("########") { continue; }
            if line == "[companion]" { cur = Some(Item { scale: 1.0, ..Default::default() }); continue; }
            if line == "[/companion]" {
                if let Some(it) = cur.take() { if valid_id(&it.id) { lib.items.push(it); } }
                continue;
            }
            let Some((k, v)) = line.split_once(':') else { continue };
            let v = unesc(v.strip_prefix(' ').unwrap_or(v));
            match (&mut cur, k) {
                (Some(it), "id") => it.id = v,
                (Some(it), "name") => it.name = v,
                (Some(it), "author") => it.author = v,
                (Some(it), "license") => it.license = v,
                (Some(it), "version") => it.version = v,
                (Some(it), "scale") => it.scale = v.parse().unwrap_or(1.0),
                (Some(it), "offset_y") => it.offset_y = v.parse().unwrap_or(0.0),
                (Some(it), "bytes") => it.bytes = v.parse().unwrap_or(0),
                (None, "active") => lib.active = v,
                _ => {}
            }
        }
        if !lib.items.iter().any(|i| i.id == lib.active) { lib.active.clear(); }
        lib
    }

    pub fn render(&self) -> String {
        let mut s = format!("{BEGIN}\nactive: {}\n\n", self.active);
        for it in &self.items {
            s.push_str(&format!(
                "[companion]\nid: {}\nname: {}\nauthor: {}\nlicense: {}\nversion: {}\nscale: {}\noffset_y: {}\nbytes: {}\n[/companion]\n\n",
                it.id, esc(&it.name), esc(&it.author), esc(&it.license), esc(&it.version), it.scale, it.offset_y, it.bytes));
        }
        s.push_str(END);
        s.push('\n');
        s
    }
}

pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn new(base: &Path) -> Store { Store { dir: base.join("companions") } }
    fn manifest(&self) -> PathBuf { self.dir.parent().unwrap_or(&self.dir).join("companions.txt") }
    fn model(&self, id: &str) -> PathBuf { self.dir.join(format!("{id}.vrm")) }

    pub fn load(&self) -> Library { fs::read_to_string(self.manifest()).map(|t| Library::parse(&t)).unwrap_or_default() }

    fn save(&self, lib: &Library) -> Result<(), String> {
        let path = self.manifest();
        if let Some(p) = path.parent() { fs::create_dir_all(p).map_err(|e| e.to_string())?; }
        let tmp = path.with_extension("txt.tmp");
        fs::write(&tmp, lib.render()).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn add(&self, file_name: &str, bytes: &[u8]) -> Result<Item, String> {
        let info = check(bytes)?;
        let mut lib = self.load();
        if lib.items.len() >= MAX_MODELS { return Err(format!("The companion library is full ({MAX_MODELS} models). Remove one first.")); }
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let id = format!("c{ms:x}{:x}", lib.items.len());
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        fs::write(self.model(&id), bytes).map_err(|e| e.to_string())?;
        let stem = Path::new(file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let item = Item {
            id, name: if info.name.is_empty() { stem.chars().take(60).collect() } else { info.name.chars().take(60).collect() },
            author: info.author.chars().take(120).collect(), license: info.license.chars().take(200).collect(),
            version: info.version, scale: 1.0, offset_y: 0.0, bytes: bytes.len() as u64,
        };
        lib.items.push(item.clone());
        self.save(&lib)?;
        Ok(item)
    }

    pub fn select(&self, id: Option<&str>) -> Result<Library, String> {
        let mut lib = self.load();
        match id {
            Some(i) if lib.items.iter().any(|x| x.id == i) => lib.active = i.to_string(),
            Some(_) => return Err("That companion is not in your library".into()),
            None => lib.active.clear(),
        }
        self.save(&lib)?;
        Ok(lib)
    }

    pub fn remove(&self, id: &str) -> Result<Library, String> {
        let mut lib = self.load();
        lib.items.retain(|i| i.id != id);
        if lib.active == id { lib.active.clear(); }
        if valid_id(id) { let _ = fs::remove_file(self.model(id)); }
        self.save(&lib)?;
        Ok(lib)
    }

    pub fn tune(&self, id: &str, scale: f64, offset_y: f64) -> Result<Library, String> {
        let mut lib = self.load();
        let it = lib.items.iter_mut().find(|i| i.id == id).ok_or("That companion is not in your library")?;
        it.scale = scale.clamp(0.3, 3.0);
        it.offset_y = offset_y.clamp(-1.0, 1.0);
        self.save(&lib)?;
        Ok(lib)
    }

    pub fn read(&self, id: &str) -> Result<Vec<u8>, String> {
        if !valid_id(id) || !self.load().items.iter().any(|i| i.id == id) { return Err("Unknown companion".into()); }
        fs::read(self.model(id)).map_err(|e| e.to_string())
    }
}

#[derive(Default, Debug)]
pub struct Info {
    pub name: String,
    pub author: String,
    pub license: String,
    pub version: String,
}

fn le32(b: &[u8], at: usize) -> Option<u32> { b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])) }

fn image_size(d: &[u8]) -> Option<(u32, u32)> {
    if d.len() > 24 && d.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((u32::from_be_bytes(d[16..20].try_into().ok()?), u32::from_be_bytes(d[20..24].try_into().ok()?)));
    }
    if d.len() > 4 && d[0] == 0xFF && d[1] == 0xD8 {
        let mut i = 2;
        while i + 9 < d.len() {
            if d[i] != 0xFF { i += 1; continue; }
            let m = d[i + 1];
            if m == 0xFF { i += 1; continue; }
            if (0xC0..=0xCF).contains(&m) && ![0xC4, 0xC8, 0xCC].contains(&m) {
                return Some((u16::from_be_bytes([d[i + 7], d[i + 8]]) as u32, u16::from_be_bytes([d[i + 5], d[i + 6]]) as u32));
            }
            if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) { i += 2; continue; }
            i += 2 + u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        }
    }
    None
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

pub fn check(b: &[u8]) -> Result<Info, String> {
    if b.len() > MAX_FILE { return Err(format!("This file is larger than {} MB", MAX_FILE / 1024 / 1024)); }
    if b.len() < 28 || &b[0..4] != b"glTF" { return Err("This is not a VRM model (.vrm files are glTF binaries)".into()); }
    if le32(b, 4) != Some(2) { return Err("Unsupported glTF version".into()); }
    if le32(b, 8).map(|l| l as usize) != Some(b.len()) { return Err("The file is damaged (length mismatch)".into()); }
    let jl = le32(b, 12).ok_or("The file is damaged")? as usize;
    if le32(b, 16) != Some(0x4E4F534A) || jl > MAX_JSON || 20 + jl > b.len() { return Err("The file is damaged (bad header)".into()); }
    let json: Value = serde_json::from_slice(&b[20..20 + jl]).map_err(|_| "The file is damaged (unreadable model description)".to_string())?;
    let bin: &[u8] = {
        let at = 20 + jl;
        match (le32(b, at), le32(b, at + 4)) {
            (Some(l), Some(0x004E4942)) if at + 8 + l as usize <= b.len() => &b[at + 8..at + 8 + l as usize],
            _ => &[],
        }
    };

    let used: Vec<&str> = json["extensionsUsed"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    let v1 = used.contains(&"VRMC_vrm");
    if !v1 && !used.contains(&"VRM") { return Err("This glTF file is not a VRM model (no VRM data found)".into()); }

    for kind in ["buffers", "images"] {
        for item in json[kind].as_array().into_iter().flatten() {
            if item.get("uri").is_some() { return Err("This model refers to outside files. Export it as a single .vrm file.".into()); }
        }
    }

    let acc = json["accessors"].as_array();
    let count = |i: &Value| i.as_u64().and_then(|i| acc?.get(i as usize)).and_then(|a| a["count"].as_u64()).unwrap_or(0);
    let mut tris = 0u64;
    for mesh in json["meshes"].as_array().into_iter().flatten() {
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            if p["mode"].as_u64().map_or(false, |m| m != 4) { continue; }
            let n = if p.get("indices").is_some() { count(&p["indices"]) } else { count(&p["attributes"]["POSITION"]) };
            tris += n / 3;
        }
    }
    if tris > MAX_TRIANGLES { return Err(format!("This model is too detailed ({tris} triangles; the limit is {MAX_TRIANGLES}). Reduce it in your 3D tool.")); }

    let views = json["bufferViews"].as_array();
    for img in json["images"].as_array().into_iter().flatten() {
        let Some(v) = img["bufferView"].as_u64().and_then(|i| views?.get(i as usize)) else { return Err("A texture in this model is not stored inside the file".into()) };
        let (off, len) = (v["byteOffset"].as_u64().unwrap_or(0) as usize, v["byteLength"].as_u64().unwrap_or(0) as usize);
        let data = bin.get(off..off.saturating_add(len)).ok_or("The file is damaged (a texture is cut off)")?;
        let (w, h) = image_size(data).ok_or("A texture uses an unsupported format (use PNG or JPEG)")?;
        if w > MAX_TEXTURE || h > MAX_TEXTURE { return Err(format!("A texture is {w}x{h}; the limit is {MAX_TEXTURE}x{MAX_TEXTURE}. Shrink the textures in your 3D tool.")); }
    }

    let meta = if v1 { &json["extensions"]["VRMC_vrm"]["meta"] } else { &json["extensions"]["VRM"]["meta"] };
    Ok(Info {
        name: text(if v1 { &meta["name"] } else { &meta["title"] }),
        author: text(if v1 { &meta["authors"] } else { &meta["author"] }),
        license: { let l = text(if v1 { &meta["licenseUrl"] } else { &meta["licenseName"] }); if l.is_empty() { text(&meta["otherLicenseUrl"]) } else { l } },
        version: if v1 { "1.0".into() } else { "0.x".into() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut j = json.as_bytes().to_vec();
        while j.len() % 4 != 0 { j.push(b' '); }
        let mut b = bin.to_vec();
        while b.len() % 4 != 0 { b.push(0); }
        let total = 12 + 8 + j.len() + if b.is_empty() { 0 } else { 8 + b.len() };
        let mut o = b"glTF".to_vec();
        o.extend((2u32).to_le_bytes()); o.extend((total as u32).to_le_bytes());
        o.extend((j.len() as u32).to_le_bytes()); o.extend(0x4E4F534Au32.to_le_bytes()); o.extend(&j);
        if !b.is_empty() { o.extend((b.len() as u32).to_le_bytes()); o.extend(0x004E4942u32.to_le_bytes()); o.extend(&b); }
        o
    }

    #[test]
    fn accepts_vrm1_and_reads_meta() {
        let g = glb(r#"{"asset":{"version":"2.0"},"extensionsUsed":["VRMC_vrm"],"extensions":{"VRMC_vrm":{"meta":{"name":"Aya","authors":["Me","You"],"licenseUrl":"https://vrm.dev/licenses/1.0/"}}}}"#, &[]);
        let i = check(&g).unwrap();
        assert_eq!((i.name.as_str(), i.author.as_str(), i.version.as_str()), ("Aya", "Me, You", "1.0"));
    }

    #[test]
    fn rejects_bad_files() {
        assert!(check(b"hello").is_err());
        assert!(check(&glb(r#"{"asset":{"version":"2.0"}}"#, &[])).unwrap_err().contains("not a VRM"));
        let ext = glb(r#"{"extensionsUsed":["VRMC_vrm"],"images":[{"uri":"http://x/y.png"}]}"#, &[]);
        assert!(check(&ext).unwrap_err().contains("outside files"));
        let mut cut = glb(r#"{"extensionsUsed":["VRM"]}"#, &[]);
        cut.pop();
        assert!(check(&cut).is_err());
    }

    #[test]
    fn limits_triangles_and_textures() {
        let many = glb(r#"{"extensionsUsed":["VRM"],"accessors":[{"count":3000000}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}]}"#, &[]);
        assert!(check(&many).unwrap_err().contains("too detailed"));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(8192u32.to_be_bytes()); png.extend(8192u32.to_be_bytes()); png.extend([0u8; 8]);
        let big = glb(&format!(r#"{{"extensionsUsed":["VRM"],"images":[{{"bufferView":0}}],"bufferViews":[{{"byteOffset":0,"byteLength":{}}}]}}"#, png.len()), &png);
        assert!(check(&big).unwrap_err().contains("texture"));
    }

    #[test]
    fn real_model_if_provided() {
        let Ok(path) = std::env::var("WORKMGMT_TEST_VRM") else { return };
        let bytes = std::fs::read(path).unwrap();
        let i = check(&bytes).unwrap();
        assert!(!i.name.is_empty() && !i.version.is_empty());
        let dir = std::env::temp_dir().join(format!("mimi-test-{}", std::process::id()));
        let st = Store::new(&dir);
        let it = st.add("sample.vrm", &bytes).unwrap();
        assert_eq!(st.read(&it.id).unwrap().len(), bytes.len());
        assert!(st.read("../x").is_err());
        st.select(Some(&it.id)).unwrap();
        assert_eq!(st.load().active, it.id);
        st.remove(&it.id).unwrap();
        assert!(st.load().items.is_empty() && st.read(&it.id).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn library_roundtrip() {
        let lib = Library { active: "c1".into(), items: vec![Item { id: "c1".into(), name: "A\nb\\c".into(), scale: 1.5, offset_y: -0.2, ..Default::default() }] };
        let back = Library::parse(&lib.render());
        assert_eq!(back.active, "c1");
        assert_eq!((back.items[0].name.as_str(), back.items[0].scale, back.items[0].offset_y), ("A\nb\\c", 1.5, -0.2));
        assert!(!valid_id("../x") && valid_id("c1a2"));
    }
}
