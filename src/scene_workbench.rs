//! Shared scene document for the local editor UI and command client.
use serde_json::{json, Value};
use std::{collections::HashSet, fs, io::Write, path::{Path, PathBuf}};

#[derive(Clone)]
enum Edit {
    Field { key: &'static str, before: Option<Value>, after: Option<Value> },
    Entry { key: &'static str, index: usize, before: Option<Value>, after: Option<Value> },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64=AtomicU64::new(1);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path=std::env::temp_dir().join(format!("io-workbench-{}-{}.json",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            let scene=json!({"version":1,"dimensions":[80,80,20],"origin":[0,0,0],
                "camera":{"target":[40,40,1],"zoom":2},"assets":[{"name":"cube","builtin":"box"}],
                "items":[{"name":"tree","asset":"cube","position":[5,6,0]}]});
            fs::write(&path,serde_json::to_vec_pretty(&scene).unwrap()).unwrap();Self(path)
        }
    }
    impl Drop for Fixture { fn drop(&mut self){let _=fs::remove_file(&self.0);} }
    #[test]
    fn scene_edits_validate_undo_redo_and_save_without_losing_other_data() {
        let f=Fixture::new();let mut doc=SceneDocument::open(&f.0).unwrap();
        doc.command(&json!({"op":"item.add","item":{"name":"house","asset":"cube","position":[10,11,0]}})).unwrap();
        doc.command(&json!({"op":"item.set","name":"house","values":{"position":[12,13,1]}})).unwrap();
        doc.command(&json!({"op":"camera.set","values":{"zoom":3}})).unwrap();
        doc.command(&json!({"op":"light.upsert","light":{"id":2,"type":"point","position":[3,4,2],"range":8}})).unwrap();
        assert_eq!(doc.data()["lighting"]["lights"].as_array().unwrap().len(),2);
        assert!(doc.dirty());
        doc.command(&json!({"op":"undo"})).unwrap();assert!(doc.data().get("lighting").is_none());
        doc.command(&json!({"op":"redo"})).unwrap();assert_eq!(doc.data()["lighting"]["lights"][1]["id"],2);
        doc.save().unwrap();assert!(!doc.dirty());
        let reopened=SceneDocument::open(&f.0).unwrap();
        assert_eq!(reopened.data()["items"][1]["position"],json!([12,13,1]));
        assert_eq!(reopened.data()["camera"]["zoom"],3);
        assert_eq!(reopened.data()["assets"][0]["name"],"cube");
        doc.command(&json!({"op":"undo"})).unwrap();assert!(doc.dirty());
        doc.command(&json!({"op":"redo"})).unwrap();assert!(!doc.dirty());
    }
    #[test]
    fn rejects_invalid_edits_and_external_changes_without_losing_draft() {
        let f=Fixture::new();let mut doc=SceneDocument::open(&f.0).unwrap();let original=doc.data().clone();
        assert!(doc.command(&json!({"op":"camera.set","values":{"zoom":-1}})).is_err());
        assert!(doc.command(&json!({"op":"item.add","item":{"name":"tree","asset":"cube","position":[0,0,0]}})).is_err());
        assert!(doc.command(&json!({"op":"item.set","name":"tree","values":{"scale":[-1,1,1]}})).is_err());
        assert!(doc.command(&json!({"op":"light.upsert","light":{"id":2,"type":"point","position":[0,0,0],"range":1,"casts_shadows":true}})).is_err());
        assert_eq!(doc.data(),&original);assert!(!doc.dirty());
        doc.command(&json!({"op":"item.set","name":"tree","values":{"position":[8,9,0]}})).unwrap();
        fs::write(&f.0,b"external edit").unwrap();
        assert!(doc.save().unwrap_err().contains("changed on disk"));
        assert!(doc.reload().is_err());
        assert_eq!(doc.data()["items"][0]["position"],json!([8,9,0]));
        assert_eq!(fs::read(&f.0).unwrap(),b"external edit");
    }
    #[test]
    fn hillside_design_opens_as_a_shared_editor_draft() {
        let path=Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/hillside-village.json");
        let doc=SceneDocument::open(&path).unwrap();let state=doc.summary();
        assert!(state["items"].as_array().unwrap().len()>2_000);
        assert!(doc.data()["items"].as_array().unwrap().iter().any(|item|item.get("foliage").is_some()));
        assert!(state["lighting"]["lights"].as_array().unwrap().len()>1);
        assert!(!doc.dirty());
    }
}
#[derive(Clone)]
struct History { edit: Edit, before: u64, after: u64 }

pub struct SceneDocument {
    path: PathBuf,
    source: Vec<u8>,
    data: Value,
    history: Vec<History>,
    redo: Vec<History>,
    state: u64,
    saved: u64,
    next_state: u64,
}

fn validate(data: &Value) -> Result<(), String> {
    let config: crate::config::SceneConfig = serde_json::from_value(data.clone()).map_err(|e| e.to_string())?;
    config.validate()?;
    let mut names = HashSet::new();
    for item in &config.items {
        if item.name.trim().is_empty() || !names.insert(item.name.as_str()) {
            return Err(format!("item names must be nonempty and unique: {}", item.name));
        }
        if item.position.iter().any(|v| !v.is_finite() || v.abs()>1_000_000.) || !item.yaw_degrees.is_finite()
            || item.scale.iter().any(|v| !v.is_finite() || *v<=0.)
            || item.tint.iter().any(|v| !v.is_finite() || *v<0.)
            || (item.asset.is_some() == item.appearance.is_some()) {
            return Err(format!("invalid item transform or asset: {}",item.name));
        }
    }
    let mut assets = HashSet::new();
    for asset in &config.assets {
        if asset.name.trim().is_empty() || !assets.insert(asset.name.as_str()) {
            return Err(format!("asset names must be nonempty and unique: {}", asset.name));
        }
        asset.source()?;
    }
    Ok(())
}

/// Create a new flat, physical map without overwriting an existing design.
pub fn create_scene(path: &Path, width: f32, depth: f32) -> Result<(), String> {
    if !width.is_finite() || !depth.is_finite() || !(4. ..=1000.).contains(&width) || !(4. ..=1000.).contains(&depth) {
        return Err("width and depth must be between 4 and 1000".into());
    }
    let scene=json!({"version":1,"origin":[0,0,0],"dimensions":[width,depth,100],
        "camera":{"target":[width/2.,depth/2.,0.],"zoom":1.7,"render_distance":100},
        "assets":[{"name":"box","builtin":"box"}],
        "items":[{"name":"ground","asset":"box","position":[0,0,-0.25],"scale":[width,depth,0.25],"tint":[0.25,0.4,0.2],
            "physics_body":{"type":"static"},"collider":{"shape":{"type":"box","half_extents":[width/2.,depth/2.,0.125]},"offset":[width/2.,depth/2.,0.125]}}],
        "lighting":{"ambient":[0.3,0.3,0.3],"lights":[{"id":1,"type":"directional","direction":[0.4,-0.6,1],"intensity":0.7}]}});
    let bytes=serde_json::to_vec_pretty(&scene).map_err(|e| e.to_string())?;
    let mut file=fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| e.to_string())?;
    if let Err(e)=file.write_all(&bytes).and_then(|_|file.sync_all()) { let _=fs::remove_file(path); return Err(e.to_string()); }
    Ok(())
}

impl Edit {
    fn apply(&self, data: &mut Value, forward: bool) -> Result<(), String> {
        let (before, after) = match self {
            Self::Field { before, after, .. } | Self::Entry { before, after, .. } => {
                if forward { (before, after) } else { (after, before) }
            }
        };
        match self {
            Self::Field { key, .. } => {
                let object = data.as_object_mut().ok_or("scene must be an object")?;
                if let Some(value) = after { object.insert((*key).into(), value.clone()); }
                else { object.remove(*key); }
            }
            Self::Entry { key, index, .. } => {
                let array = data.get_mut(*key).and_then(Value::as_array_mut).ok_or("missing scene collection")?;
                match (before, after) {
                    (None, Some(value)) if *index <= array.len() => array.insert(*index, value.clone()),
                    (Some(_), None) if *index < array.len() => { array.remove(*index); },
                    (Some(_), Some(value)) if *index < array.len() => array[*index] = value.clone(),
                    _ => return Err("stale scene edit".into()),
                }
            }
        }
        Ok(())
    }
}

impl SceneDocument {
    pub fn open(path: &Path) -> Result<Self, String> {
        let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
        let source = fs::read(&path).map_err(|e| e.to_string())?;
        let mut data: Value = serde_json::from_slice(&source).map_err(|e| e.to_string())?;
        if data.get("assets").is_none() { data["assets"] = json!([]); }
        validate(&data)?;
        Ok(Self { path, source, data, history: Vec::new(), redo: Vec::new(), state: 0, saved: 0, next_state: 1 })
    }
    pub fn path(&self) -> &Path { &self.path }
    pub fn data(&self) -> &Value { &self.data }
    pub fn dirty(&self) -> bool { self.state != self.saved }
    pub fn revision(&self) -> u64 { self.state }
    fn edit(&mut self, edit: Edit) -> Result<(), String> {
        edit.apply(&mut self.data, true)?;
        if let Err(error) = validate(&self.data) {
            edit.apply(&mut self.data, false)?;
            return Err(error);
        }
        let history = History { edit, before: self.state, after: self.next_state };
        self.state = self.next_state;
        self.next_state = self.next_state.checked_add(1).ok_or("editor revision exhausted")?;
        self.history.push(history);
        if self.history.len() > 100 { self.history.remove(0); }
        self.redo.clear();
        Ok(())
    }
    fn field(&mut self, key: &'static str, after: Value) -> Result<(), String> {
        self.edit(Edit::Field { key, before: self.data.get(key).cloned(), after: Some(after) })
    }
    fn entry(&mut self, key: &'static str, index: usize, before: Option<Value>, after: Option<Value>) -> Result<(), String> {
        self.edit(Edit::Entry { key, index, before, after })
    }
    fn index(&self, key: &str, name: &str) -> Result<usize, String> {
        self.data.get(key).and_then(Value::as_array).ok_or("missing scene collection")?
            .iter().position(|item| item.get("name").and_then(Value::as_str)==Some(name))
            .ok_or_else(|| format!("unknown {key} entry: {name}"))
    }
    pub fn summary(&self) -> Value {
        let items = self.data["items"].as_array().unwrap();
        let entries: Vec<_> = items.iter().map(|item| json!({"name":item["name"],"asset":item.get("asset"),
            "appearance":item.get("appearance"),"position":item["position"],"yaw_degrees":item.get("yaw_degrees"),"scale":item.get("scale")})).collect();
        let assets: Vec<_> = self.data.get("assets").and_then(Value::as_array).into_iter().flatten()
            .filter_map(|a| a.get("name").and_then(Value::as_str)).collect();
        json!({"path":self.path.to_string_lossy(),"revision":self.state,"dirty":self.dirty(),
            "dimensions":self.data["dimensions"],"origin":self.data["origin"],"camera":self.data["camera"],
            "lighting":self.data.get("lighting"),"items":entries,"assets":assets,
            "undo":!self.history.is_empty(),"redo":!self.redo.is_empty()})
    }
    pub fn command(&mut self, request: &Value) -> Result<Value, String> {
        let op = request.get("op").and_then(Value::as_str).ok_or("missing op")?;
        let name = || request.get("name").and_then(Value::as_str).ok_or("missing name");
        match op {
            "state" => return Ok(self.summary()),
            "undo" => {
                let h = self.history.pop().ok_or("nothing to undo")?;
                h.edit.apply(&mut self.data, false)?; self.state=h.before; self.redo.push(h);
            }
            "redo" => {
                let h = self.redo.pop().ok_or("nothing to redo")?;
                h.edit.apply(&mut self.data, true)?; self.state=h.after; self.history.push(h);
            }
            "item.add" | "asset.add" => {
                let (key, value_key) = if op=="item.add" { ("items","item") } else { ("assets","asset") };
                let value = request.get(value_key).cloned().ok_or("missing entry")?;
                let new_name = value.get("name").and_then(Value::as_str).ok_or("entry needs a name")?;
                if self.index(key,new_name).is_ok() { return Err(format!("duplicate name: {new_name}")); }
                let index = self.data[key].as_array().ok_or("missing collection")?.len();
                self.entry(key,index,None,Some(value))?;
            }
            "item.set" => {
                let index=self.index("items",name()?)?;
                let before=self.data["items"][index].clone(); let mut after=before.clone();
                let patch=request.get("values").and_then(Value::as_object).ok_or("missing values object")?;
                let target=after.as_object_mut().ok_or("invalid item")?;
                for (key,value) in patch {
                    if !["position","yaw_degrees","scale","tint"].contains(&key.as_str()) { return Err(format!("unsupported item field: {key}")); }
                    target.insert(key.clone(),value.clone());
                }
                self.entry("items",index,Some(before),Some(after))?;
            }
            "item.remove" => {
                let index=self.index("items",name()?)?;let before=self.data["items"][index].clone();
                self.entry("items",index,Some(before),None)?;
            }
            "camera.set" => {
                let mut camera=self.data["camera"].clone();
                let patch=request.get("values").and_then(Value::as_object).ok_or("missing values object")?;
                let target=camera.as_object_mut().ok_or("invalid camera")?;
                for (key,value) in patch {
                    if !["target","zoom","render_distance","projection","orbit","follow"].contains(&key.as_str()) { return Err(format!("unsupported camera field: {key}")); }
                    target.insert(key.clone(),value.clone());
                }
                self.field("camera",camera)?;
            }
            "lighting.set" => self.field("lighting",request.get("lighting").cloned().ok_or("missing lighting")?)?,
            "light.upsert" => {
                let light=request.get("light").cloned().ok_or("missing light")?;
                let id=light.get("id").and_then(Value::as_u64).filter(|n| *n>0).ok_or("light requires a nonzero id")?;
                let mut lighting=self.data.get("lighting").filter(|v| !v.is_null()).cloned().unwrap_or(json!({"ambient":[0.3,0.3,0.3],"lights":[{"id":1,"type":"directional","direction":[0.4,-0.6,1.0],"intensity":0.7}]}));
                let lights=lighting.get_mut("lights").and_then(Value::as_array_mut).ok_or("lighting requires lights array")?;
                if let Some(i)=lights.iter().position(|l| l.get("id").and_then(Value::as_u64)==Some(id)) { lights[i]=light; } else { lights.push(light); }
                self.field("lighting",lighting)?;
            }
            "light.remove" => {
                let id=request.get("id").and_then(Value::as_u64).ok_or("missing light id")?;
                let mut lighting=self.data.get("lighting").cloned().ok_or("no lighting")?;
                let lights=lighting.get_mut("lights").and_then(Value::as_array_mut).ok_or("no lights")?;
                let i=lights.iter().position(|l|l.get("id").and_then(Value::as_u64)==Some(id)).ok_or("unknown light")?;
                lights.remove(i);self.field("lighting",lighting)?;
            }
            _ => return Err(format!("unknown command: {op}")),
        }
        Ok(json!({"revision":self.state,"dirty":self.dirty()}))
    }
    pub fn snapshot_bytes(&self) -> Result<Vec<u8>, String> {
        // Keep large generated scenes usable in version control: one item per line.
        let obj=self.data.as_object().ok_or("scene must be an object")?;
        let mut out=String::from("{\n");
        for (n,(key,value)) in obj.iter().enumerate() {
            if n>0 { out.push_str(",\n"); }
            out.push_str("  ");out.push_str(&serde_json::to_string(key).map_err(|e| e.to_string())?);out.push_str(": ");
            if key=="items" {
                out.push_str("[\n");
                let items=value.as_array().ok_or("invalid items")?;
                for (i,item) in items.iter().enumerate() {
                    out.push_str("    ");out.push_str(&serde_json::to_string(item).map_err(|e| e.to_string())?);
                    if i+1<items.len() { out.push(','); } out.push('\n');
                }
                out.push_str("  ]");
            } else {
                out.push_str(&serde_json::to_string(value).map_err(|e| e.to_string())?);
            }
        }
        out.push_str("\n}\n");Ok(out.into_bytes())
    }
    pub fn save(&mut self) -> Result<(), String> {
        validate(&self.data)?;
        if fs::read(&self.path).map_err(|e| e.to_string())? != self.source { return Err("scene changed on disk; reload before saving".into()); }
        let bytes=self.snapshot_bytes()?;
        let temporary=self.path.with_extension(format!("io-edit-{}-{}.tmp",std::process::id(),self.next_state));
        let mut file=fs::OpenOptions::new().write(true).create_new(true).open(&temporary).map_err(|e| e.to_string())?;
        let result=(|| -> std::io::Result<()> { file.set_permissions(fs::metadata(&self.path)?.permissions())?; file.write_all(&bytes)?; file.sync_all()?; fs::rename(&temporary,&self.path) })();
        if let Err(e)=result { let _=fs::remove_file(temporary);return Err(e.to_string()); }
        self.source=bytes;self.saved=self.state;Ok(())
    }
    pub fn reload(&mut self) -> Result<(), String> {
        if self.dirty() { return Err("save or undo unsaved edits before reloading".into()); }
        *self=Self::open(&self.path)?;Ok(())
    }
}
