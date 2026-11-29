use velora_terminal::TerminalClient;
use uuid::Uuid;
#[tokio::main]
async fn main(){if let Err(e)=run().await{eprintln!("{e}");std::process::exit(1)}}
async fn run()->Result<(),String>{
    let args:Vec<String>=std::env::args().skip(1).collect();
    if args.is_empty()||args[0]=="help"{println!("SIMULATION / NOT REAL MONEY\nvelora-terminal info | list | new-key | create <request-uuid> <minor-units> <description> | detail <payment-id> | capture <payment-id> | cancel <payment-id>\nConfigure VELORA_ORIGIN and VELORA_DEVICE_KEY in the process environment. Keep the same request UUID after a failed connection.");return Ok(());}
    if args[0]=="new-key"&&args.len()==1{println!("{}",Uuid::new_v4());return Ok(());}
    let origin=std::env::var("VELORA_ORIGIN").map_err(|_|"VELORA_ORIGIN required")?;
    let key=std::env::var("VELORA_DEVICE_KEY").map_err(|_|"VELORA_DEVICE_KEY required")?;
    let c=TerminalClient::new(&origin,key)?;
    let id=|s:&str|Uuid::parse_str(s).map_err(|_|"invalid UUID".to_owned());
    let v=match (args[0].as_str(),args.len()){
        ("info",1)=>c.info().await?,("list",1)=>c.payments().await?,("create",4)=>c.create(id(&args[1])?,&args[2],&args[3]).await?,("detail",2)=>c.detail(id(&args[1])?).await?,("capture",2)=>c.capture(id(&args[1])?).await?,("cancel",2)=>c.cancel(id(&args[1])?).await?,_=>return Err("invalid arguments; use help".into())};
    println!("{}",serde_json::to_string_pretty(&v).map_err(|_|"encoding failed")?);Ok(())
}
