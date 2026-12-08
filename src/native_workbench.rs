//! Native editor draft and local command socket. Mutations stay on the app thread.
use crate::{scene_workbench::SceneDocument, IoApp};
use serde_json::{json, Value};
use std::{fs, io::{BufRead, BufReader, Write}, net::{TcpListener, TcpStream},
    path::{Path,PathBuf}, process::{Child,Command}, sync::{atomic::{AtomicBool,Ordering},mpsc,Arc},
    time::Duration};

struct Request { value: Value, reply: mpsc::SyncSender<Value> }
pub struct Workbench {
    doc: SceneDocument,
    requests: mpsc::Receiver<Request>,
    stop: Arc<AtomicBool>,
    preview: Option<(Child,PathBuf)>,
    counter: u64,
    pub port: u16,
    category: usize,
    selected: usize,
    status: String,
    closing: bool,
}
fn reply(stream: &mut TcpStream, value: &Value) {
    if let Ok(mut data)=serde_json::to_vec(value) { data.push(b'\n');let _=stream.write_all(&data); }
}
fn client(mut stream: TcpStream, sender: &mpsc::Sender<Request>) {
    let _=stream.set_read_timeout(Some(Duration::from_secs(5)));
    let cloned=match stream.try_clone(){Ok(s)=>s,Err(_)=>return};
    let mut bytes=Vec::new();
    let read=BufReader::new(cloned).take(1_048_577).read_until(b'\n',&mut bytes);
    let value=match read.and_then(|_|serde_json::from_slice::<Value>(&bytes).map_err(std::io::Error::other)) {
        Ok(v) if bytes.len()<=1_048_576=>v,
        _=>{reply(&mut stream,&json!({"ok":false,"error":"invalid or oversized request"}));return;}
    };
    let (tx,rx)=mpsc::sync_channel(1);
    if sender.send(Request{value,reply:tx}).is_err(){return;}
    match rx.recv_timeout(Duration::from_secs(45)) {
        Ok(value)=>reply(&mut stream,&value),
        Err(_)=>reply(&mut stream,&json!({"ok":false,"error":"editor did not respond"})),
    }
}
use std::io::Read;
impl Workbench {
    fn new(path:&Path, port:u16)->Result<Self,String> {
        let doc=SceneDocument::open(path)?;
        let listener=TcpListener::bind(("127.0.0.1",port)).map_err(|e|format!("editor socket: {e}"))?;
        let port=listener.local_addr().map_err(|e|e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e|e.to_string())?;
        let (sender,requests)=mpsc::channel();let stop=Arc::new(AtomicBool::new(false));let done=stop.clone();
        std::thread::Builder::new().name("io-editor-socket".into()).spawn(move||{
            while !done.load(Ordering::Relaxed) {
                match listener.accept(){Ok((stream,_))=>client(stream,&sender),
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>std::thread::sleep(Duration::from_millis(10)),
                    Err(_)=>break}
            }
        }).map_err(|e|e.to_string())?;
        Ok(Self {doc,requests,stop,preview:None,counter:0,port,category:0,selected:0,
            status:"EDIT DRAFT - APPLY OPENS A NATIVE PREVIEW".into(),closing:false})
    }
    fn stop_preview(&mut self){if let Some((mut child,path))=self.preview.take(){let _=child.kill();let _=child.wait();let _=fs::remove_file(path);}}
    fn snapshot(&mut self)->Result<PathBuf,String>{
        let bytes=self.doc.snapshot_bytes()?;let parent=self.doc.path().parent().ok_or("scene has no parent")?;
        for _ in 0..100 {self.counter+=1;let path=parent.join(format!(".io-editor-preview-{}-{}.json",std::process::id(),self.counter));
            match fs::OpenOptions::new().write(true).create_new(true).open(&path){
                Ok(mut file)=>{if let Err(e)=file.write_all(&bytes).and_then(|_|file.sync_all()){let _=fs::remove_file(&path);return Err(e.to_string());}return Ok(path)},
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e.to_string())
            }}Err("cannot create preview file".into())
    }
    fn validated(&mut self)->Result<PathBuf,String>{let p=self.snapshot()?;if let Err(e)=crate::validate_scene(&p){let _=fs::remove_file(&p);return Err(e)}Ok(p)}
    fn command(&mut self, request:&Value)->Result<Value,String>{
        let op=request.get("op").and_then(Value::as_str).ok_or("missing op")?;
        match op {
            "status"=>Ok(json!({"revision":self.doc.revision(),"dirty":self.doc.dirty(),"port":self.port})),
            "save"=>{let path=self.validated()?;let _=fs::remove_file(path);self.doc.save()?;Ok(json!({"saved":true,"revision":self.doc.revision()}))},
            "reload"=>{self.doc.reload()?;self.selected=0;Ok(json!({"reloaded":true}))},
            "apply"=>{let path=self.validated()?;let executable=std::env::current_exe().map_err(|e|e.to_string())?;
                self.stop_preview();
                let mut command=Command::new(executable);command.arg("--scene").arg(&path);
                if let Some(frame)=std::env::var_os("IO_WORKBENCH_FRAME") {command.env("IO_LIVE_FRAME",frame);}
                let child=match command.spawn(){Ok(child)=>child,Err(e)=>{let _=fs::remove_file(path);return Err(e.to_string())}};
                self.preview=Some((child,path));Ok(json!({"preview":"started","revision":self.doc.revision(),"dirty":self.doc.dirty()}))},
            "preview.stop"=>{self.stop_preview();Ok(json!({"preview":"stopped"}))},
            "shutdown"=>{if self.doc.dirty() && request.get("discard").and_then(Value::as_bool)!=Some(true){return Err("unsaved edits remain; save, undo, or use shutdown --discard".into())}self.closing=true;Ok(json!({"shutdown":true}))},
            "open"|"create"=>Err("open or create a scene with a new editor launch".into()),
            _=>self.doc.command(request),
        }
    }
    fn run(&mut self,value:&Value)->Result<Value,String>{
        let result=self.command(value);
        self.status=match &result {Ok(_)=>match value.get("op").and_then(Value::as_str).unwrap_or("") {
            "save"=>"SCENE SAVED".into(),"apply"=>"NATIVE PREVIEW STARTED".into(),"reload"=>"RELOADED FROM DISK".into(),
            "undo"|"redo"=>"HISTORY UPDATED".into(),"state"|"status"=>self.status.clone(),
            _=>"DRAFT UPDATED - APPLY TO PREVIEW".into()},Err(e)=>e.clone()};
        result
    }
    fn poll(&mut self){while let Ok(req)=self.requests.try_recv(){let response=match self.run(&req.value){Ok(v)=>json!({"ok":true,"result":v}),Err(e)=>json!({"ok":false,"error":e})};let _=req.reply.send(response);}}
    fn objects(&self)->&[Value]{self.doc.data().get("items").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])}
    fn lights(&self)->Vec<Value>{self.doc.data().get("lighting").and_then(|v|v.get("lights")).and_then(Value::as_array).cloned().unwrap_or_else(||vec![json!({"id":1,"type":"directional","direction":[0.4,-0.6,1.0],"intensity":0.7})])}
    fn count(&self)->usize{match self.category {0=>self.objects().len(),1=>self.lights().len(),_=>1}}
    fn selected_value(&self)->Option<Value>{match self.category{0=>self.objects().get(self.selected).cloned(),1=>self.lights().get(self.selected).cloned(),_=>self.doc.data().get("camera").cloned()}}
    fn fields(&self)->Vec<(&'static str,&'static str,Option<usize>)>{
        match self.category {
            0=>vec![("POSITION X","position",Some(0)),("POSITION Y","position",Some(1)),("POSITION Z","position",Some(2)),("YAW DEGREES","yaw_degrees",None),("SCALE X","scale",Some(0)),("SCALE Y","scale",Some(1)),("SCALE Z","scale",Some(2))],
            1=>{
                let light=self.selected_value().unwrap_or(Value::Null);let kind=light.get("type").and_then(Value::as_str).unwrap_or("directional");
                let mut v=Vec::new();if kind!="directional"{v.extend([("POSITION X","position",Some(0)),("POSITION Y","position",Some(1)),("POSITION Z","position",Some(2)),("RANGE","range",None)]);}
                if kind!="point"{v.extend([("DIRECTION X","direction",Some(0)),("DIRECTION Y","direction",Some(1)),("DIRECTION Z","direction",Some(2))]);}
                v.extend([("INTENSITY","intensity",None),("COLOR R","color",Some(0)),("COLOR G","color",Some(1)),("COLOR B","color",Some(2))]);
                if kind=="spot"{v.extend([("INNER ANGLE","inner_angle_degrees",None),("OUTER ANGLE","outer_angle_degrees",None)]);}
                if kind=="directional"{v.push(("SHADOW 0 OR 1","casts_shadows",None));}v
            }
            _=>vec![("TARGET X","target",Some(0)),("TARGET Y","target",Some(1)),("TARGET Z","target",Some(2)),("ZOOM","zoom",None),("RENDER DISTANCE","render_distance",None)]
        }
    }
    fn edit_field(&mut self,field:usize,value:f32)->Result<(),String>{
        if !value.is_finite(){return Err("invalid number".into())}let specs=self.fields();let (_,key,index)=*specs.get(field).ok_or("unknown field")?;
        let current=self.selected_value().ok_or("nothing selected")?;
        let default=match key {"scale"|"color"=>json!([1.,1.,1.]),"direction"=>json!([0.,0.,1.]),"position"|"target"=>json!([0.,0.,0.]),"intensity"=>json!(1.),"render_distance"=>json!(120.),_=>json!(0.)};
        let mut next=current.get(key).cloned().unwrap_or(default);
        if let Some(axis)=index {next.as_array_mut().ok_or("invalid vector")?[axis]=json!(value);} else if key=="casts_shadows" {next=json!(value>=0.5);} else {next=json!(value);}
        let request=match self.category {
            0=>json!({"op":"item.set","name":current["name"],"values":{(key):next}}),
            1=>{let mut light=current;light[key]=next;json!({"op":"light.upsert","light":light})},
            _=>json!({"op":"camera.set","values":{(key):next}}),
        };
        self.run(&request).map(|_|())
    }
    fn action(&mut self, action:u32)->Result<(),String>{
        let request=match action {
            1=>json!({"op":"undo"}),2=>json!({"op":"redo"}),3=>json!({"op":"save"}),4=>json!({"op":"apply"}),
            5=>json!({"op":"reload"}),6=>json!({"op":"preview.stop"}),
            7=>{let mut item=self.objects().get(self.selected).cloned().ok_or("select an object")?;let base=item["name"].as_str().ok_or("invalid item")?.to_owned();
                let mut i=1;while self.objects().iter().any(|v|v["name"].as_str()==Some(&format!("{base}-copy-{i}"))){i+=1;}
                item["name"]=json!(format!("{base}-copy-{i}"));json!({"op":"item.add","item":item})},
            8=>{let id=self.lights().iter().filter_map(|v|v["id"].as_u64()).max().unwrap_or(0)+1;
                let target=self.doc.data()["camera"]["target"].clone();json!({"op":"light.upsert","light":{"id":id,"type":"point","position":target,"range":8.,"intensity":1.}})},
            9=>{let item=self.objects().get(self.selected).ok_or("select an object")?;json!({"op":"item.remove","name":item["name"]})},
            10=>{let assets=self.doc.data()["assets"].as_array().ok_or("scene has no assets")?;
                let asset=assets.iter().find(|a|a["name"]=="box").or_else(||assets.iter().find(|a|a["name"]=="crate"))
                    .or_else(||assets.first()).and_then(|a|a["name"].as_str()).ok_or("scene has no assets")?;
                let mut i=1;while self.objects().iter().any(|v|v["name"].as_str()==Some(&format!("object-{i}"))){i+=1;}
                json!({"op":"item.add","item":{"name":format!("object-{i}"),"asset":asset,"position":self.doc.data()["camera"]["target"]}})},
            _=>return Err("unknown editor action".into()),
        };self.run(&request)?;if action==7||action==8||action==10{self.selected=self.count().saturating_sub(1)}else{self.selected=self.selected.min(self.count().saturating_sub(1))}Ok(())
    }
}
impl Drop for Workbench {fn drop(&mut self){self.stop.store(true,Ordering::Relaxed);self.stop_preview();}}

#[repr(C)]
pub struct IoWorkbenchView {
    enabled:u32, category:u32, selected:u32, count:u32, dirty:u32, preview:u32, port:u32, field_count:u32,
    names:[[u8;64];8], labels:[[u8;32];16], values:[f32;16], selected_name:[u8;64], status:[u8;160], path:[u8;256],
}
impl Default for IoWorkbenchView {fn default()->Self{Self {enabled:0,category:0,selected:0,count:0,dirty:0,preview:0,port:0,field_count:0,
    names:[[0;64];8],labels:[[0;32];16],values:[0.;16],selected_name:[0;64],status:[0;160],path:[0;256]}}}
fn text(out:&mut [u8],value:&str){for (dest,src) in out.iter_mut().take(value.len()).zip(value.bytes()){*dest=if src.is_ascii(){src}else{b'?'}}if let Some(last)=out.last_mut(){*last=0}}
fn field_value(value:&Value,key:&str,index:Option<usize>)->f32 {
    let val=value.get(key).and_then(|v|index.map_or(Some(v),|i|v.get(i)));
    val.and_then(|v|v.as_f64().or_else(||v.as_bool().map(|b|if b{1.}else{0.}))).map(|v|v as f32)
        .unwrap_or(match key{"scale"|"color"|"intensity"=>1.,"render_distance"=>120.,_=>0.})
}
/// # Safety
/// `app` must be a live app exclusively owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn io_app_workbench_enable(app:*mut IoApp,port:u16)->bool {
    let Some(app)=(unsafe{app.as_mut()}) else{return false};
    let result=std::env::var_os("IO_SCENE").ok_or("workbench requires --scene".to_string())
        .and_then(|path|Workbench::new(Path::new(&path),port));
    match result {Ok(editor)=>{eprintln!("Native editor socket: 127.0.0.1:{}",editor.port);app.workbench=Some(editor);true},
        Err(e)=>{eprintln!("Native editor: {e}");false}}
}
/// # Safety
/// `app` must be live and exclusively owned. Returns true when shutdown was requested.
#[no_mangle]
pub unsafe extern "C" fn io_app_workbench_poll(app:*mut IoApp)->bool {
    let Some(editor)=(unsafe{app.as_mut()}).and_then(|app|app.workbench.as_mut()) else{return false};
    editor.poll();editor.closing
}
/// # Safety
/// `app` and `out` must be valid and nonoverlapping.
#[no_mangle]
pub unsafe extern "C" fn io_app_workbench_view(app:*const IoApp,out:*mut IoWorkbenchView)->bool {
    let (Some(app),Some(out))=((unsafe{app.as_ref()}),(unsafe{out.as_mut()})) else{return false};
    *out=IoWorkbenchView::default();let Some(e)=&app.workbench else{return true};
    out.enabled=1;out.category=e.category as u32;out.selected=e.selected as u32;out.count=e.count() as u32;
    out.dirty=e.doc.dirty() as u32;out.preview=e.preview.is_some() as u32;out.port=e.port as u32;
    for i in 0..8 {let index=e.selected/8*8+i;let label=match e.category{
        0=>e.objects().get(index).and_then(|v|v.get("name")).and_then(Value::as_str).map(str::to_owned),
        1=>e.lights().get(index).map(|v|format!("{} {}",v["id"],v["type"].as_str().unwrap_or("LIGHT"))),
        _=>(index==0).then(||"CAMERA".into())};if let Some(label)=label{text(&mut out.names[i],&label);}}
    if let Some(value)=e.selected_value(){
        let name=match e.category{0=>value["name"].as_str().unwrap_or("OBJECT").to_owned(),1=>format!("LIGHT {} {}",value["id"],value["type"].as_str().unwrap_or("")),_=>"CAMERA SETTINGS".into()};
        text(&mut out.selected_name,&name);
        for (i,(label,key,index)) in e.fields().iter().take(16).enumerate(){text(&mut out.labels[i],label);out.values[i]=field_value(&value,key,*index);out.field_count+=1;}
    }
    text(&mut out.status,&e.status);text(&mut out.path,&e.doc.path().display().to_string());true
}
/// # Safety
/// `app` must be live and exclusively owned.
#[no_mangle]
pub unsafe extern "C" fn io_app_workbench_mode(app:*mut IoApp,category:u32)->bool {
    let Some(e)=(unsafe{app.as_mut()}).and_then(|app|app.workbench.as_mut()) else{return false};
    if category>2{return false}e.category=category as usize;e.selected=0;true
}
/// # Safety
/// `app` must be live and exclusively owned.
#[no_mangle]
pub unsafe extern "C" fn io_app_workbench_select(app:*mut IoApp,index:u32)->bool {
    let Some(e)=(unsafe{app.as_mut()}).and_then(|app|app.workbench.as_mut()) else{return false};
    if index as usize>=e.count(){return false}e.selected=index as usize;true
}
/// # Safety
/// `app` must be live and exclusively owned.
#[no_mangle]
pub unsafe extern "C" fn io_app_workbench_edit(app:*mut IoApp,field:u32,value:f32)->bool {
    let Some(e)=(unsafe{app.as_mut()}).and_then(|app|app.workbench.as_mut()) else{return false};
    match e.edit_field(field as usize,value){Ok(())=>true,Err(error)=>{e.status=error;false}}
}
/// # Safety
/// `app` must be live and exclusively owned.
#[no_mangle]
pub unsafe extern "C" fn io_app_workbench_action(app:*mut IoApp,action:u32)->bool {
    let Some(e)=(unsafe{app.as_mut()}).and_then(|app|app.workbench.as_mut()) else{return false};
    match e.action(action){Ok(())=>true,Err(error)=>{e.status=error;false}}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new()->Self {
            let path=std::env::temp_dir().join(format!("io-native-editor-{}-{}.json",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/workbench-design.json"),&path).unwrap();Self(path)
        }
    }
    impl Drop for Fixture {fn drop(&mut self){let _=fs::remove_file(&self.0);}}
    fn request(editor:&mut Workbench, value:Value)->Value {
        let port=editor.port;
        let client=std::thread::spawn(move||{
            let mut stream=TcpStream::connect(("127.0.0.1",port)).unwrap();
            serde_json::to_writer(&mut stream,&value).unwrap();stream.write_all(b"\n").unwrap();
            let mut line=String::new();BufReader::new(stream).read_line(&mut line).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        });
        let deadline=std::time::Instant::now()+Duration::from_secs(5);
        while !client.is_finished() && std::time::Instant::now()<deadline {editor.poll();std::thread::sleep(Duration::from_millis(2));}
        assert!(client.is_finished(),"socket request timed out");client.join().unwrap()
    }
    #[test]
    fn socket_and_native_controls_share_one_validated_document() {
        let fixture=Fixture::new();let mut editor=Workbench::new(&fixture.0,0).unwrap();
        let result=request(&mut editor,json!({"op":"item.set","name":"landmark","values":{"position":[7,8,1]}}));
        assert_eq!(result["ok"],true);assert!(editor.doc.dirty());
        editor.selected=1;assert_eq!(field_value(&editor.selected_value().unwrap(),"position",Some(0)),7.);
        editor.edit_field(0,12.).unwrap();
        assert_eq!(request(&mut editor,json!({"op":"state"}))["result"]["items"][1]["position"],json!([12.,8,1]));
        editor.action(1).unwrap();assert_eq!(editor.objects()[1]["position"],json!([7,8,1]));
        editor.action(2).unwrap();
        editor.category=2;editor.edit_field(4,120.).unwrap();
        editor.category=1;editor.action(8).unwrap();assert_eq!(editor.lights().len(),3);
        assert_eq!(request(&mut editor,json!({"op":"shutdown"}))["ok"],false);
        assert_eq!(request(&mut editor,json!({"op":"save"}))["ok"],true);
        let reopened=SceneDocument::open(&fixture.0).unwrap();
        assert_eq!(reopened.data()["camera"]["render_distance"],120.);
        assert_eq!(reopened.data()["lighting"]["lights"].as_array().unwrap().len(),3);
        assert_eq!(request(&mut editor,json!({"op":"shutdown"}))["ok"],true);
        assert!(editor.closing);
    }
}
