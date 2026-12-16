use atc_cli::{commands::Command, format, rpc_client::RpcClient};
use std::env;
fn print_help() {
    println!("atc-cli 0.1.0");
    println!("Usage: atc-cli [--addr HOST:PORT] <chain-id|boot-hash|peers|ping>");
    println!("Default RPC address: 127.0.0.1:6585");
}
fn main() {
    let mut args = env::args().skip(1);
    let mut addr = String::from("127.0.0.1:6585");
    let mut command = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_help();
                return;
            }
            "--version" | "-V" => {
                println!("atc-cli 0.1.0");
                return;
            }
            "--addr" => {
                addr = match args.next() {
                    Some(v) => v,
                    None => {
                        eprintln!("--addr requires HOST:PORT");
                        std::process::exit(2)
                    }
                }
            }
            name => {
                command = Command::parse(name);
                if command.is_none() {
                    eprintln!("unknown command: {name}");
                    std::process::exit(2)
                }
                break;
            }
        }
    }
    let Some(command) = command else {
        print_help();
        std::process::exit(2)
    };
    let mut client = RpcClient::new(addr);
    let result = match command {
        Command::ChainId => client.chain_id().map(|v| format::chain_id(&v)),
        Command::BootHash => client.boot_hash().map(|v| format::boot_hash(&v)),
        Command::Peers => client.peers().map(format::peers),
        Command::Ping => client.ping().map(|v| format::ping(&v)),
    };
    match result {
        Ok(v) => println!("{v}"),
        Err(e) => {
            eprintln!("RPC error: {e}");
            std::process::exit(1)
        }
    }
}
