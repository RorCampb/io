//! CLI launcher and client for the native scene editor.
use serde_json::{json, Value};
use std::{env, io::{BufRead,BufReader,Write}, net::TcpStream, path::{Path,PathBuf},
    process::{Command,ExitCode,Stdio}, time::{Duration,Instant}};
const PORT:u16=3764;
const USAGE:&str="Usage: io-editor [--port N] open SCENE [--engine PATH] | new PATH WIDTH DEPTH | create PATH WIDTH DEPTH | state | save | reload | apply | stop | undo | redo | shutdown [--discard] | asset add NAME FILE | item add NAME ASSET X Y Z | item move NAME X Y Z | item remove NAME | camera set FIELD VALUE | light point ID X Y Z RANGE | light remove ID | raw JSON";

fn number(value:&str)->Result<f32,String>{let n=value.parse::<f32>().map_err(|_|format!("invalid number: {value}"))?;if n.is_finite(){Ok(n)}else{Err("number must be finite".into())}}
fn engine()->PathBuf {env::current_exe().ok().and_then(|p|p.parent().map(|p|p.join("io"))).filter(|p|p.is_file()).unwrap_or_else(||PathBuf::from("build/release/io"))}
fn send(port:u16,value:&Value)->Result<Value,String>{
    let mut stream=TcpStream::connect(("127.0.0.1",port)).map_err(|e|format!("cannot connect to editor on port {port}: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(45))).map_err(|e|e.to_string())?;
    serde_json::to_writer(&mut stream,value).map_err(|e|e.to_string())?;stream.write_all(b"\n").map_err(|e|e.to_string())?;
    let mut line=String::new();BufReader::new(stream).read_line(&mut line).map_err(|e|e.to_string())?;
    let response:Value=serde_json::from_str(&line).map_err(|e|e.to_string())?;
    if response.get("ok").and_then(Value::as_bool)!=Some(true){return Err(response["error"].as_str().unwrap_or("editor error").into())}
    Ok(response["result"].clone())
}
fn launch(path:&Path,port:u16,binary:&Path)->Result<(),String>{
    if port==0{return Err("choose a nonzero editor port".into())}
    if TcpStream::connect(("127.0.0.1",port)).is_ok(){return Err(format!("port {port} is already in use"))}
    let path=path.canonicalize().map_err(|e|e.to_string())?;
    let mut child=Command::new(binary).arg("--scene").arg(&path).arg("--workbench").arg("--editor-port").arg(port.to_string())
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|format!("cannot launch {}: {e}",binary.display()))?;
    let deadline=Instant::now()+Duration::from_secs(45);
    loop {
        if send(port,&json!({"op":"status"})).is_ok(){println!("Native editor opened: {} (port {port})",path.display());return Ok(())}
        if let Some(status)=child.try_wait().map_err(|e|e.to_string())?{return Err(format!("native editor exited during startup: {status}"))}
        if Instant::now()>=deadline{return Err("native editor did not become ready within 45 seconds".into())}
        std::thread::sleep(Duration::from_millis(100));
    }
}
fn run()->Result<(),String>{
    let mut args:Vec<String>=env::args().skip(1).collect();let mut port=PORT;
    if let Some(i)=args.iter().position(|s|s=="--port") {if i+1>=args.len(){return Err("--port requires a number".into())}port=args[i+1].parse().map_err(|_|"invalid port")?;args.drain(i..=i+1);}
    match args.as_slice(){
        [cmd] if cmd=="help"||cmd=="--help"||cmd=="-h"=>{println!("{USAGE}");Ok(())},
        [cmd,path] if cmd=="open"=>launch(Path::new(path),port,&engine()),
        [cmd,path,flag,binary] if cmd=="open"&&flag=="--engine"=>launch(Path::new(path),port,Path::new(binary)),
        [cmd,path,w,d] if cmd=="new"=>{io::scene_workbench::create_scene(Path::new(path),number(w)?,number(d)?)?;launch(Path::new(path),port,&engine())},
        [cmd,path,w,d] if cmd=="create"=>{io::scene_workbench::create_scene(Path::new(path),number(w)?,number(d)?)?;println!("Created {path}");Ok(())},
        _=>{let request=match args.as_slice(){
            [cmd] if ["state","status","save","reload","apply","undo","redo","shutdown"].contains(&cmd.as_str())=>json!({"op":cmd}),
            [cmd,flag] if cmd=="shutdown"&&flag=="--discard"=>json!({"op":"shutdown","discard":true}),
            [cmd] if cmd=="stop"=>json!({"op":"preview.stop"}),
            [cmd,raw] if cmd=="raw"=>serde_json::from_str(raw).map_err(|e|format!("invalid JSON: {e}"))?,
            [group,cmd,name,file] if group=="asset"&&cmd=="add"=>json!({"op":"asset.add","asset":{"name":name,"file":file}}),
            [group,cmd,name,x,y,z] if group=="item"&&cmd=="move"=>json!({"op":"item.set","name":name,"values":{"position":[number(x)?,number(y)?,number(z)?]}}),
            [group,cmd,name,asset,x,y,z] if group=="item"&&cmd=="add"=>json!({"op":"item.add","item":{"name":name,"asset":asset,"position":[number(x)?,number(y)?,number(z)?]}}),
            [group,cmd,name] if group=="item"&&cmd=="remove"=>json!({"op":"item.remove","name":name}),
            [group,cmd,field,value] if group=="camera"&&cmd=="set"=>json!({"op":"camera.set","values":{(field):number(value)?}}),
            [group,cmd,id] if group=="light"&&cmd=="remove"=>json!({"op":"light.remove","id":id.parse::<u64>().map_err(|_|"invalid id")?}),
            [group,cmd,id,x,y,z,range] if group=="light"&&cmd=="point"=>json!({"op":"light.upsert","light":{"id":id.parse::<u64>().map_err(|_|"invalid id")?,"type":"point","position":[number(x)?,number(y)?,number(z)?],"range":number(range)?}}),
            _=>return Err(USAGE.into())};println!("{}",serde_json::to_string_pretty(&send(port,&request)?).map_err(|e|e.to_string())?);Ok(())}
    }
}
fn main()->ExitCode{match run(){Ok(())=>ExitCode::SUCCESS,Err(e)=>{eprintln!("io-editor: {e}");ExitCode::FAILURE}}}
