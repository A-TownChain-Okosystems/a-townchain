// Copyright (c) 2026 Michael Wroblewski — Apache-2.0
//! Devnet-RPC Stufe 2/3 with ATC-STD-600 Chain Identity representation.
//!
//! `submit_tx` nimmt eine signierte Wallet-Transaktion an: der Node prueft
//! Chain-ID, Signatur, DID-Bindung, Nonce und Replay-Schutz im Mempool, bevor
//! sie in den naechsten Block wandert. Ehrlich: keine Auth/TLS, Devnet-only.

use crate::bootstrap::Genesis;
use crate::did::DidRegistry;
use crate::mempool::{Mempool, MempoolError, TxEnvelope};
use crate::peers::PeerTable;
use atc_wallet::tx::{Transaction, TxType};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};
use std::net::{TcpListener, TcpStream};

const MAX_RPC_REQUEST_BYTES: usize = 8 * 1024;

/// Laufender Konsens-Zustand (SCR-0117), vom Node-Treiber aktualisiert.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsensusStatus {
    /// Zuletzt finalisierte Blockhoehe.
    pub height: u64,
    /// Anzahl erfolgreicher Runden.
    pub finalized_rounds: u64,
    pub validators: usize,
    /// Benoetigte Voting-Power fuer 2/3-Quorum.
    pub quorum_power: u64,
    /// Stimmen der letzten finalisierten Runde.
    pub last_voters: usize,
    /// Hash des letzten finalisierten Blocks (hex).
    pub last_hash: String,
}

pub struct DevnetRpc {
    pub chain_id: String,
    /// 256-Bit-Bindungs-Hash der Genesis, hex (kein 64-Bit-Traversal).
    pub boot_hash: String,
    pub peer_count: usize,
    /// DID-Registry (SEC-P0-004) — lesbar ueber `DID <did>`.
    pub registry: DidRegistry,
    /// Konsens-Status, geteilt mit dem Runden-Treiber.
    pub consensus: Arc<Mutex<ConsensusStatus>>,
    /// Transaktions-Mempool, geteilt mit dem Konsens-Loop.
    pub mempool: Arc<Mutex<Mempool>>,
}

impl DevnetRpc {
    pub fn from_state(genesis: &Genesis, peers: &PeerTable) -> Self {
        DevnetRpc {
            chain_id: genesis.chain_id.clone(),
            boot_hash: crate::chain::hash_hex(&genesis.boot_hash256()),
            peer_count: peers.len(),
            registry: DidRegistry::new(),
            consensus: Arc::new(Mutex::new(ConsensusStatus::default())),
            mempool: Arc::new(Mutex::new(Mempool::new(1024))),
        }
    }

    /// Mempool anbinden (geteilter Zustand mit dem Konsens-Loop).
    pub fn with_mempool(mut self, mempool: Arc<Mutex<Mempool>>) -> Self {
        self.mempool = mempool;
        self
    }

    /// Konsens-Status anbinden (geteilter Zustand mit dem Runden-Treiber).
    pub fn with_consensus(mut self, status: Arc<Mutex<ConsensusStatus>>) -> Self {
        self.consensus = status;
        self
    }

    fn consensus_snapshot(&self) -> ConsensusStatus {
        self.consensus
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// Registry anbinden (Persistenz + Aufloesung ueber RPC).
    pub fn with_registry(mut self, registry: DidRegistry) -> Self {
        self.registry = registry;
        self
    }

    pub fn answer(&self, req: &str) -> String {
        let cmd = req.trim();
        if let Some(did) = cmd.strip_prefix("DID ") {
            let did = did.trim();
            return match self.registry.resolve(did) {
                Ok(doc) => format!(
                    "version={} keys={} epoch={} current={}",
                    doc.version,
                    doc.keys.len(),
                    self.registry.epoch(),
                    doc.current_key()
                        .map(|k| crate::did::hex_lower(&k))
                        .unwrap_or_else(|| "-".to_string()),
                ),
                Err(_) => "ERR: Unbekannte DID".to_string(),
            };
        }
        match cmd {
            "CHAIN_ID" => self.chain_id.clone(),
            "BOOT_HASH" => self.boot_hash.clone(),
            "PEERS" => self.peer_count.to_string(),
            "PING" => "PONG".to_string(),
            "DID_COUNT" => self.registry.len().to_string(),
            "DID_EPOCH" => self.registry.epoch().to_string(),
            "HEIGHT" => self.consensus_snapshot().height.to_string(),
            "BEST_HASH" => {
                let h = self.consensus_snapshot().last_hash;
                if h.is_empty() { "-".to_string() } else { h }
            }
            "CONSENSUS" => {
                let c = self.consensus_snapshot();
                format!(
                    "height={} finalized_rounds={} validators={} quorum_power={} last_voters={} last_hash={}",
                    c.height,
                    c.finalized_rounds,
                    c.validators,
                    c.quorum_power,
                    c.last_voters,
                    if c.last_hash.is_empty() { "-" } else { &c.last_hash }
                )
            }
            "MEMPOOL" => self
                .mempool
                .lock()
                .map(|pool| format!("pending={}", pool.len()))
                .unwrap_or_else(|_| "ERR: Mempool nicht verfuegbar".to_string()),
            other => format!("ERR: unbekannter Befehl {}", other),
        }
    }
}

pub fn serve(addr: &str, state: DevnetRpc) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                if let Err(e) = handle(stream, &state) {
                    eprintln!("RPC-Verbindung beendet: {}", e);
                }
            }
            Err(e) => {
                eprintln!("RPC-Accept fehlgeschlagen: {}", e);
            }
        }
    }
    Ok(())
}

fn handle(stream: TcpStream, state: &DevnetRpc) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    let bytes_read = reader.take((MAX_RPC_REQUEST_BYTES + 1) as u64).read_line(&mut line)?;
    if bytes_read == 0 {
        return Ok(());
    }
    if bytes_read > MAX_RPC_REQUEST_BYTES || !line.ends_with('\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "RPC request too large or missing newline",
        ));
    }
    let resp = if line.trim().starts_with('{') { state.answer_json(&line) } else { state.answer(&line) };
    let mut w = stream;
    w.write_all(resp.as_bytes())?;
    w.write_all(b"
")?;
    Ok(())
}

impl DevnetRpc {
    pub fn answer_json(&self, req: &str) -> String {
        // Parse the complete JSON document before dispatch. Substring extraction
        // could otherwise accept malformed requests or read fields from nested data.
        let parsed: serde_json::Value = match serde_json::from_str(req) {
            Ok(value) => value,
            Err(_) => {
                return "{\\"jsonrpc\\":\\"2.0\\",\\"id\\":null,\\"error\\":{\\"code\\":-32700,\\"message\\":\\"parse error\\"}}".to_string()
            }
        };
        let invalid = |id: &str| {
            format!(
                "{{\\"jsonrpc\\":\\"2.0\\",\\"id\\":{},\\"error\\":{{\\"code\\":-32600,\\"message\\":\\"invalid request\\"}}}}",
                id
            )
        };
        if parsed.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
            return invalid("null");
        }
        let id = match parsed.get("id").and_then(serde_json::Value::as_u64) {
            Some(id) => id,
            None => return invalid("null"),
        };
        let method = match parsed.get("method").and_then(serde_json::Value::as_str) {
            Some(method) if !method.is_empty() => method,
            _ => return invalid(&id.to_string()),
        };
        let result = match method {
            "chain_id" => self.chain_id.clone(),
            "boot_hash" => self.boot_hash.clone(),
            "peers" => self.peer_count.to_string(),
            "ping" => "pong".to_string(),
            "did_count" => self.registry.len().to_string(),
            "height" => self.consensus_snapshot().height.to_string(),
            "consensus" => {
                let c = self.consensus_snapshot();
                format!(
                    "height={} rounds={} validators={} quorum={}",
                    c.height, c.finalized_rounds, c.validators, c.quorum_power
                )
            }
            "did_epoch" => self.registry.epoch().to_string(),
            "mempool_size" => self
                .mempool
                .lock()
                .map(|pool| pool.len().to_string())
                .unwrap_or_default(),
            "submit_tx" => return self.submit_tx_json(id, req),
            _ => return format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":\"method not found\"}}}}", id),
        };
        format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":\"{}\"}}", id, result)

    }
}

/// Wire-Format einer signierten Wallet-Transaktion (Wallet -> Node).
#[derive(Deserialize)]
struct WireEnvelope {
    tx: WireTx,
    public_key: String,
    signature: String,
}

#[derive(Deserialize)]
struct WireTx {
    chain_id: u64,
    tx_type: u8,
    sender_did: String,
    #[serde(default)]
    recipient_did: Option<String>,
    /// Betraege sind Dezimalstrings: u128 wird nie als JSON-Float uebertragen.
    amount: String,
    gas_price: u64,
    gas_limit: u64,
    nonce: u64,
    timestamp: u64,
    #[serde(default)]
    payload_hex: String,
    poh_hash: String,
}

impl DevnetRpc {
    /// JSON-RPC `submit_tx`: Aufnahme in den Mempool mit vollstaendiger Pruefung
    /// (Chain-ID, Signatur, DID-Bindung, Nonce, Replay).
    fn submit_tx_json(&self, id: u64, req: &str) -> String {
        let parsed: serde_json::Value = match serde_json::from_str(req) {
            Ok(value) => value,
            Err(_) => return rpc_error(id, -32700, "parse error"),
        };
        let params = match parsed.get("params") {
            Some(params) => params,
            None => return rpc_error(id, -32602, "missing params"),
        };
        let env = match envelope_from_params(params) {
            Ok(env) => env,
            Err(message) => return rpc_error(id, -32602, &message),
        };
        let mut pool = match self.mempool.lock() {
            Ok(pool) => pool,
            Err(_) => return rpc_error(id, -32000, "mempool unavailable"),
        };
        match pool.admit(env) {
            Ok(tx_id) => format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":\"{}\"}}",
                id,
                crate::did::hex_lower(&tx_id)
            ),
            Err(err) => rpc_error(id, -32001, mempool_reason(&err)),
        }
    }
}

fn rpc_error(id: u64, code: i64, message: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":\"{}\"}}}}",
        id, code, message
    )
}

fn mempool_reason(err: &MempoolError) -> &'static str {
    match err {
        MempoolError::InvalidChainId => "invalid chain id",
        MempoolError::InvalidSignature => "invalid signature",
        MempoolError::SenderNotBound => "sender did not bound to public key",
        MempoolError::NonceGap { .. } => "nonce gap",
        MempoolError::NonceTooLow { .. } => "nonce too low",
        MempoolError::DuplicateTransaction => "duplicate transaction",
        MempoolError::Full => "mempool full",
        MempoolError::UnknownDid => "unknown did",
        MempoolError::KeyMismatch => "public key is not the did's current key",
    }
}

fn envelope_from_params(params: &serde_json::Value) -> Result<TxEnvelope, String> {
    let wire: WireEnvelope =
        serde_json::from_value(params.clone()).map_err(|_| "invalid params".to_string())?;
    let tx_type = match wire.tx.tx_type {
        0 => TxType::Transfer,
        1 => TxType::Stake,
        2 => TxType::Unstake,
        3 => TxType::Contract,
        _ => return Err("invalid tx_type".to_string()),
    };
    let amount = wire
        .tx
        .amount
        .parse::<u128>()
        .map_err(|_| "invalid amount".to_string())?;
    Ok(TxEnvelope {
        tx: Transaction {
            chain_id: wire.tx.chain_id,
            tx_type,
            sender_did: wire.tx.sender_did,
            recipient_did: wire.tx.recipient_did,
            amount,
            gas_price: wire.tx.gas_price,
            gas_limit: wire.tx.gas_limit,
            nonce: wire.tx.nonce,
            timestamp: wire.tx.timestamp,
            payload: parse_hex_bytes(&wire.tx.payload_hex)?,
            poh_hash: parse_hex_fixed(&wire.tx.poh_hash)?,
        },
        public_key: parse_hex_fixed(&wire.public_key)?,
        signature: parse_hex_fixed(&wire.signature)?,
    })
}

fn parse_hex_fixed<const N: usize>(text: &str) -> Result<[u8; N], String> {
    let bytes = parse_hex_bytes(text)?;
    bytes
        .try_into()
        .map_err(|_| format!("expected {} hex bytes", N))
}

fn parse_hex_bytes(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err("odd hex length".to_string());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks(2) {
        out.push((hex_val(pair[0])? << 4) | hex_val(pair[1])?);
    }
    Ok(out)
}

fn hex_val(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err("invalid hex".to_string()),
    }
}

fn extract_between<'a>(s: &'a str, start: &str, end: char) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let rest = &s[i..];
    let j = rest.find(end)?;
    Some(&rest[..j])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bootstrap::{devnet_boot, Genesis};

    fn test_state() -> DevnetRpc {
        let g = Genesis::devnet();
        let (peers, _) = devnet_boot(&g, &[(1, "addr1".to_string()), (2, "addr2".to_string())]).unwrap();
        DevnetRpc::from_state(&g, &peers)
    }

    #[test]
    fn rpc_antworten_deterministisch() {
        let rpc = test_state();
        assert_eq!(rpc.answer("CHAIN_ID"), "atc");
        assert_eq!(rpc.answer("PEERS"), "2");
        assert_eq!(rpc.answer("PING"), "PONG");
        assert!(!rpc.answer("BOOT_HASH").is_empty());
    }

    #[test]
    fn boot_hash_ist_256_bit_hex_und_nicht_trunkiert() {
        let genesis = Genesis::devnet();
        let rpc = DevnetRpc::from_state(&genesis, &PeerTable::new());
        let wert = rpc.answer("BOOT_HASH");
        assert_eq!(wert.len(), 64, "Boot-Hash muss 32 Byte breit sein: {}", wert);
        assert!(wert.bytes().all(|b| b.is_ascii_hexdigit()), "kein Hex: {}", wert);
        assert_eq!(wert, crate::chain::hash_hex(&genesis.boot_hash256()));
        // Ein 64-Bit-Traversal waere eine reine Zahl und damit kein Bindungs-Hash.
        assert!(wert.parse::<u64>().is_err(), "Boot-Hash darf nicht als Zahl lesbar sein");
        // JSON-RPC liefert denselben Digest.
        let json = rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"boot_hash\",\"id\":3}");
        assert!(json.contains(&wert), "JSON-RPC weicht ab: {}", json);
    }

    #[test]
    fn konsens_status_ueber_rpc() {
        use std::sync::{Arc, Mutex};
        let genesis = Genesis::devnet();
        let peers = PeerTable::new();
        let status = Arc::new(Mutex::new(ConsensusStatus {
            height: 7,
            finalized_rounds: 7,
            validators: 3,
            quorum_power: 2,
            last_voters: 3,
            last_hash: "ab12".to_string(),
        }));
        let rpc = DevnetRpc::from_state(&genesis, &peers).with_consensus(Arc::clone(&status));
        assert_eq!(rpc.answer("HEIGHT"), "7");
        assert_eq!(rpc.answer("BEST_HASH"), "ab12");
        let antwort = rpc.answer("CONSENSUS");
        assert!(antwort.contains("height=7"), "unerwartet: {antwort}");
        assert!(antwort.contains("quorum_power=2"), "unerwartet: {antwort}");
        assert!(antwort.contains("last_hash=ab12"), "unerwartet: {antwort}");
        assert!(rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"height\",\"id\":1}").contains("\"7\""));

        // Treiber aktualisiert den Stand, RPC liest ihn sofort.
        status.lock().unwrap().height = 9;
        assert_eq!(rpc.answer("HEIGHT"), "9");
    }

    #[test]
    fn jsonrpc_antworten() {
        let rpc = test_state();
        let r = rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"chain_id\",\"id\":7}");
        assert!(r.contains("\"id\":7"));
        assert!(r.contains("\"result\":\"atc\""));
    }

    #[test]
    fn jsonrpc_fehlende_id_wird_abgelehnt() {
        let rpc = test_state();
        let r = rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"ping\"}");
        assert!(r.contains("-32600"));
        assert!(r.contains("\"id\":null"));
    }

    #[test]
    fn jsonrpc_ungueltige_id_wird_abgelehnt() {
        let rpc = test_state();
        let r = rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"ping\",\"id\":\"bad\"}");
        assert!(r.contains("-32600"));
        assert!(r.contains("\"id\":null"));
    }

    #[test]
    fn rpc_loest_dids_auf() {
        use atc_wallet::keys::WalletKey;
        let key = WalletKey::from_seed([5u8; 32]).unwrap();
        let mut reg = DidRegistry::new();
        let did = reg.register(key.public_key()).unwrap();
        let rpc = test_state().with_registry(reg);

        let antwort = rpc.answer(&format!("DID {}", did));
        assert!(antwort.contains("version=1"), "Antwort: {}", antwort);
        assert!(antwort.contains("keys=1"));
        assert!(antwort.contains(&crate::did::hex_lower(&key.public_key())));
        assert_eq!(rpc.answer("DID_COUNT"), "1");
        assert_eq!(rpc.answer("DID ATC:gibtsnicht"), "ERR: Unbekannte DID");
        assert!(rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"did_count\",\"id\":1}").contains("\"result\":\"1\""));
    }

    #[test]
    fn jsonrpc_liest_id_nur_aus_dem_top_level() {
        let rpc = test_state();
        let request = "{\\"jsonrpc\\":\\"2.0\\",\\"method\\":\\"ping\\",\\"params\\":{\\"id\\":99},\\"id\\":1}";
        let response = rpc.answer_json(request);
        assert!(response.contains("\\"id\\":1"), "Antwort: {}", response);
        assert!(!response.contains("\\"id\\":99"), "Nested ID darf nicht verwendet werden: {}", response);
    }

    #[test]
    fn jsonrpc_lehnt_syntaktisch_ungueltiges_json_ab() {
        let rpc = test_state();
        let response = rpc.answer_json("{\\"jsonrpc\\":\\"2.0\\",\\"method\\":\\"ping\\",\\"id\\":1,}");
        assert!(response.contains("-32700"), "Antwort: {}", response);
        assert!(response.contains("\\"id\\":null"), "Antwort: {}", response);
    }

    #[test]
    fn jsonrpc_unbekannte_methode() {
        let rpc = test_state();
        let r = rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"gib_nichts\",\"id\":3}");
        assert!(r.contains("-32601"));
        assert!(r.contains("\"message\":\"method not found\""));
        assert!(!r.contains("gib_nichts"));
    }

    fn wallet_tx() -> (atc_wallet::rpc::SignedTransaction, [u8; 32]) {
        use atc_wallet::keys::WalletKey;
        use atc_wallet::rpc::SignedTransaction;
        use atc_wallet::tx::{Transaction, TxType, NUMERIC_CHAIN_ID};
        let key = WalletKey::from_seed([7u8; 32]).unwrap();
        let tx = Transaction {
            chain_id: NUMERIC_CHAIN_ID,
            tx_type: TxType::Transfer,
            sender_did: key.address(),
            recipient_did: Some("ATC:1111111111111111111111111111111111111111".into()),
            amount: 100,
            gas_price: 1,
            gas_limit: 1000,
            nonce: 0,
            timestamp: 1_700_000_000,
            payload: Vec::new(),
            poh_hash: [0u8; 32],
        };
        let id = tx.id().unwrap();
        (SignedTransaction::sign(&tx, &key).unwrap(), id)
    }

    fn submit_request(signed: &atc_wallet::rpc::SignedTransaction, id: u64) -> String {
        format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"submit_tx\",\"id\":{},\"params\":{}}}",
            id,
            signed.to_json_params()
        )
    }

    #[test]
    fn submit_tx_nimmt_wallet_transaktion_auf() {
        let (signed, tx_id) = wallet_tx();
        let rpc = test_state();
        let answer = rpc.answer_json(&submit_request(&signed, 9));
        assert!(answer.contains("\"id\":9"), "Antwort: {}", answer);
        assert!(
            answer.contains(&crate::did::hex_lower(&tx_id)),
            "Tx-ID fehlt: {}",
            answer
        );
        assert_eq!(rpc.answer("MEMPOOL"), "pending=1");
        assert_eq!(
            rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"mempool_size\",\"id\":1}"),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\"1\"}"
        );

        // Zweite Einreichung derselben Tx ist Replay.
        let replay = rpc.answer_json(&submit_request(&signed, 10));
        assert!(replay.contains("-32001"), "Antwort: {}", replay);
        assert!(replay.contains("duplicate transaction"), "Antwort: {}", replay);
    }

    #[test]
    fn submit_tx_lehnt_manipulierte_transaktion_ab() {
        let (mut signed, _) = wallet_tx();
        signed.tx.amount += 1;
        let rpc = test_state();
        let answer = rpc.answer_json(&submit_request(&signed, 11));
        assert!(answer.contains("-32001"), "Antwort: {}", answer);
        assert!(answer.contains("invalid signature"), "Antwort: {}", answer);
        assert_eq!(rpc.answer("MEMPOOL"), "pending=0");
    }

    #[test]
    fn submit_tx_lehnt_kaputte_parameter_ab() {
        let rpc = test_state();
        let answer = rpc.answer_json("{\"jsonrpc\":\"2.0\",\"method\":\"submit_tx\",\"id\":12}");
        assert!(answer.contains("-32602"), "Antwort: {}", answer);
        let answer = rpc.answer_json(
            "{\"jsonrpc\":\"2.0\",\"method\":\"submit_tx\",\"id\":13,\"params\":{\"tx\":{}}}",
        );
        assert!(answer.contains("-32602"), "Antwort: {}", answer);
    }
}
