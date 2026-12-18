// Copyright (c) 2026 Michael Wroblewski — Apache-2.0
//! Wallet -> Node -> Mempool -> Konsens -> Block: der Transaktionspfad
//! end-to-end ueber echte TCP-Sockets.

use atc_node::bootstrap::{devnet_boot, Genesis};
use atc_node::chain::Chain;
use atc_node::consensus::ConsensusEngine;
use atc_node::mempool::{Mempool, TxLedger};
use atc_node::rpc::{serve, ConsensusStatus, DevnetRpc};
use atc_wallet::keys::WalletKey;
use atc_wallet::rpc::{NodeClient, SignedTransaction, SubmitError};
use atc_wallet::tx::{Transaction, TxType, NUMERIC_CHAIN_ID};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn start_node() -> (u16, Arc<Mutex<Chain>>, Arc<Mutex<Mempool>>) {
    let genesis = Genesis::devnet();
    let (peers, _) =
        devnet_boot(&genesis, &[(1, "atc-node-1".into()), (2, "atc-node-2".into())])
            .expect("devnet_boot fehlgeschlagen");
    let chain = Arc::new(Mutex::new(Chain::from_genesis(&genesis)));
    let mempool = Arc::new(Mutex::new(Mempool::new(1024)));
    let state = DevnetRpc::from_state(&genesis, &peers)
        .with_consensus(Arc::new(Mutex::new(ConsensusStatus::default())))
        .with_mempool(Arc::clone(&mempool));
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe fehlgeschlagen");
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let addr = format!("127.0.0.1:{}", port);
    std::thread::spawn(move || {
        let _ = serve(&addr, state);
    });
    (port, chain, mempool)
}

fn wait_ready(port: u16) {
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("Node auf Port {} nicht erreichbar", port);
}

fn line(port: u16, cmd: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("Verbindung fehlgeschlagen");
    stream
        .write_all(format!("{}\n", cmd).as_bytes())
        .expect("Schreiben fehlgeschlagen");
    let mut answer = String::new();
    BufReader::new(stream)
        .read_line(&mut answer)
        .expect("Lesen fehlgeschlagen");
    answer.trim().to_string()
}

fn transfer(key: &WalletKey, nonce: u64) -> Transaction {
    Transaction {
        chain_id: NUMERIC_CHAIN_ID,
        tx_type: TxType::Transfer,
        sender_did: key.address(),
        recipient_did: Some("ATC:1111111111111111111111111111111111111111".into()),
        amount: 42,
        gas_price: 1,
        gas_limit: 1000,
        nonce,
        timestamp: 1_700_000_000,
        payload: Vec::new(),
        poh_hash: [0u8; 32],
    }
}

#[test]
fn wallet_tx_wird_angenommen_und_in_block_finalisiert() {
    let (port, chain, mempool) = start_node();
    wait_ready(port);
    let node_addr = format!("127.0.0.1:{}", port);
    let key = WalletKey::from_seed([1u8; 32]).unwrap();
    let signed = SignedTransaction::sign(&transfer(&key, 0), &key).unwrap();

    let tx_id = NodeClient::new(node_addr.clone())
        .submit(&signed)
        .expect("Node hat die Wallet-Tx abgelehnt");
    assert_eq!(tx_id.len(), 64, "Tx-ID muss ein 32-Byte-Hex sein: {}", tx_id);
    assert_eq!(line(port, "MEMPOOL"), "pending=1");

    // Konsens-Runde hebt den Mempool-Inhalt in den Block.
    let pending: Vec<_> = mempool
        .lock()
        .unwrap()
        .iter()
        .cloned()
        .collect();
    let mut engine = ConsensusEngine::devnet(3);
    let mut ledger = TxLedger::new();
    let outcome = {
        let mut chain = chain.lock().unwrap();
        engine
            .run_round(&mut chain, &pending, &mut ledger)
            .expect("Konsens-Runde fehlgeschlagen")
    };
    assert!(outcome.finalized, "Runde nicht finalisiert: {}", outcome.reason);
    {
        let chain = chain.lock().unwrap();
        assert_eq!(chain.height(), 1);
        assert!(
            chain.best().payload.contains(&tx_id),
            "Block-Payload enthaelt die Tx-ID nicht: {}",
            chain.best().payload
        );
    }

    // Finalisierte Txs verlassen den Mempool.
    for env in &pending {
        mempool.lock().unwrap().remove(&env.tx.id().unwrap());
    }
    assert_eq!(line(port, "MEMPOOL"), "pending=0");

    // Replay derselben Tx wird abgelehnt.
    assert_eq!(
        NodeClient::new(node_addr).submit(&signed),
        Err(SubmitError::Rejected("duplicate transaction".into()))
    );
}

#[test]
fn manipulierter_betrag_wird_abgelehnt() {
    let (port, _, _) = start_node();
    wait_ready(port);
    let key = WalletKey::from_seed([1u8; 32]).unwrap();
    let mut tampered = SignedTransaction::sign(&transfer(&key, 0), &key).unwrap();
    tampered.tx.amount += 1;

    assert_eq!(
        NodeClient::new(format!("127.0.0.1:{}", port)).submit(&tampered),
        Err(SubmitError::Rejected("invalid signature".into()))
    );
    assert_eq!(line(port, "MEMPOOL"), "pending=0");
}

#[test]
fn nonce_luecke_wird_abgelehnt() {
    let (port, _, _) = start_node();
    wait_ready(port);
    let node_addr = format!("127.0.0.1:{}", port);
    let key = WalletKey::from_seed([1u8; 32]).unwrap();
    let client = NodeClient::new(node_addr);

    client
        .submit(&SignedTransaction::sign(&transfer(&key, 0), &key).unwrap())
        .expect("Nonce 0 muss angenommen werden");
    assert_eq!(
        client.submit(&SignedTransaction::sign(&transfer(&key, 2), &key).unwrap()),
        Err(SubmitError::Rejected("nonce gap".into()))
    );
    assert_eq!(line(port, "MEMPOOL"), "pending=1");
}
