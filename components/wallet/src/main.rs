// Copyright (c) 2026 Michael Wroblewski / ShivaCore / A-TownChain-Okosystems. All Rights Reserved.
//! Wallet-CLI: Demo-Ausgabe, Adresse und Transaktions-Einreichung an einen Node.

use atc_wallet::balance::Balance;
use atc_wallet::keys::WalletKey;
use atc_wallet::rpc::{NodeClient, SignedTransaction};
use atc_wallet::tx::{Transaction, TxType, NUMERIC_CHAIN_ID};
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("submit") => {
            if let Err(message) = submit(&args[1..]) {
                eprintln!("{}", message);
                std::process::exit(1);
            }
        }
        Some("address") => println!("address={}", demo_key().address()),
        _ => demo(),
    }
}

/// `atc-wallet submit <node_addr> <recipient_did> <amount> [nonce]`
///
/// Baut eine kanonische Transfer-Transaktion, signiert sie (secp256k1, Low-S)
/// und reicht sie beim Node ein. Die Ausgabe enthaelt die Tx-ID.
fn submit(args: &[String]) -> Result<(), String> {
    if args.len() < 3 {
        return Err(
            "Aufruf: atc-wallet submit <node_addr> <recipient_did> <amount> [nonce]".to_string(),
        );
    }
    let amount = args[2]
        .parse::<u128>()
        .map_err(|_| "amount muss eine ganze Zahl sein".to_string())?;
    let nonce = match args.get(3) {
        Some(value) => value
            .parse::<u64>()
            .map_err(|_| "nonce muss eine ganze Zahl sein".to_string())?,
        None => 0,
    };
    let key = demo_key();
    let tx = Transaction {
        chain_id: NUMERIC_CHAIN_ID,
        tx_type: TxType::Transfer,
        sender_did: key.address(),
        recipient_did: Some(args[1].clone()),
        amount,
        gas_price: 1,
        gas_limit: 1000,
        nonce,
        timestamp: now_unix(),
        payload: Vec::new(),
        poh_hash: [0u8; 32],
    };
    let signed =
        SignedTransaction::sign(&tx, &key).map_err(|e| format!("Signieren fehlgeschlagen: {:?}", e))?;
    println!(
        "from={} nonce={} amount={} node={}",
        tx.sender_did, nonce, amount, args[0]
    );
    let tx_id = NodeClient::new(args[0].clone())
        .submit(&signed)
        .map_err(|e| format!("Node lehnte ab: {:?}", e))?;
    println!("accepted tx_id={}", tx_id);
    Ok(())
}

fn demo() {
    let key = demo_key();
    let public_key = key.public_key();
    let balance = Balance::default();
    println!("atc-wallet — A-TownChain-Okosystems");
    println!("address={}", key.address());
    println!("public_key={}", hex_encode(&public_key));
    println!("available={}", balance.available());
    println!("locked={}", balance.locked());
}

/// Devnet-Demo-Schluessel (deterministisch, nie fuer echte Mittel).
fn demo_key() -> WalletKey {
    WalletKey::from_seed([1u8; 32]).expect("demo seed must be a valid secp256k1 secret")
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
