// Copyright (c) 2026 Michael Wroblewski / ShivaCore / A-TownChain-Okosystems. All Rights Reserved.
//! Node-RPC-Client der Wallet: signierte Transaktionen an einen ATC-Node senden.
//!
//! Wire-Format: JSON-RPC 2.0, Methode `submit_tx`, ein Request pro Verbindung.
//! Ehrlich: kein TLS, keine Authentisierung — Devnet-Client.

use crate::keys::WalletKey;
use crate::tx::{Transaction, TxError};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

/// Signierte Transaktion im Wire-Format (kanonische Tx + Pubkey + Signatur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedTransaction {
    pub tx: Transaction,
    pub public_key: [u8; 33],
    pub signature: [u8; 64],
}

impl SignedTransaction {
    pub fn sign(tx: &Transaction, key: &WalletKey) -> Result<Self, TxError> {
        let signature = tx.sign(key)?;
        Ok(Self { tx: tx.clone(), public_key: key.public_key(), signature })
    }

    /// JSON-Parameter fuer `submit_tx` (Betrag als Dezimalstring, nie als Float).
    pub fn to_json_params(&self) -> String {
        let tx = &self.tx;
        let recipient = match &tx.recipient_did {
            Some(value) => format!("\"{}\"", escape(value)),
            None => "null".to_string(),
        };
        format!(
            "{{\"tx\":{{\"chain_id\":{},\"tx_type\":{},\"sender_did\":\"{}\",\"recipient_did\":{},\"amount\":\"{}\",\"gas_price\":{},\"gas_limit\":{},\"nonce\":{},\"timestamp\":{},\"payload_hex\":\"{}\",\"poh_hash\":\"{}\"}},\"public_key\":\"{}\",\"signature\":\"{}\"}}",
            tx.chain_id,
            tx.tx_type as u8,
            escape(&tx.sender_did),
            recipient,
            tx.amount,
            tx.gas_price,
            tx.gas_limit,
            tx.nonce,
            tx.timestamp,
            hex(&tx.payload),
            hex(&tx.poh_hash),
            hex(&self.public_key),
            hex(&self.signature),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitError {
    Io(String),
    Rejected(String),
    Protocol(String),
}

/// Minimaler Client gegen den Devnet-RPC eines ATC-Nodes.
pub struct NodeClient {
    addr: String,
}

impl NodeClient {
    pub fn new(addr: impl Into<String>) -> Self {
        Self { addr: addr.into() }
    }

    /// Sendet eine signierte Transaktion; liefert die Tx-ID (hex) oder den
    /// Ablehnungsgrund des Nodes (Signatur, DID-Bindung, Nonce, Replay).
    pub fn submit(&self, signed: &SignedTransaction) -> Result<String, SubmitError> {
        let request = format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"submit_tx\",\"id\":1,\"params\":{}}}",
            signed.to_json_params()
        );
        parse_answer(&self.call(&request)?)
    }

    /// Eine JSON-Zeile senden und eine Antwortzeile lesen.
    pub fn call(&self, request: &str) -> Result<String, SubmitError> {
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| SubmitError::Io(e.to_string()))?;
        stream
            .write_all(request.as_bytes())
            .and_then(|_| stream.write_all(b"\n"))
            .map_err(|e| SubmitError::Io(e.to_string()))?;
        let mut line = String::new();
        BufReader::new(stream)
            .read_line(&mut line)
            .map_err(|e| SubmitError::Io(e.to_string()))?;
        let answer = line.trim();
        if answer.is_empty() {
            return Err(SubmitError::Protocol("leere Antwort".to_string()));
        }
        Ok(answer.to_string())
    }
}

/// Antwort auswerten: `error.message` gewinnt vor `result`.
pub fn parse_answer(answer: &str) -> Result<String, SubmitError> {
    if let Some(message) = field(answer, "\"message\":\"") {
        return Err(SubmitError::Rejected(message.to_string()));
    }
    field(answer, "\"result\":\"")
        .map(|value| value.to_string())
        .ok_or_else(|| SubmitError::Protocol(answer.to_string()))
}

fn field<'a>(answer: &'a str, key: &str) -> Option<&'a str> {
    let start = answer.find(key)? + key.len();
    let rest = &answer[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::{TxType, NUMERIC_CHAIN_ID};
    use std::net::TcpListener;

    fn key() -> WalletKey {
        WalletKey::from_seed([7u8; 32]).unwrap()
    }

    fn tx(key: &WalletKey) -> Transaction {
        Transaction {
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
        }
    }

    #[test]
    fn params_tragen_die_kanonischen_felder() {
        let key = key();
        let signed = SignedTransaction::sign(&tx(&key), &key).unwrap();
        let params = signed.to_json_params();
        assert!(params.contains(&format!("\"sender_did\":\"{}\"", key.address())));
        assert!(params.contains("\"amount\":\"100\""));
        assert!(params.contains(&format!("\"public_key\":\"{}\"", hex(&key.public_key()))));
        assert!(params.contains(&format!("\"signature\":\"{}\"", hex(&signed.signature))));
    }

    #[test]
    fn client_liest_tx_id_aus_antwort() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let mut writer = stream;
            writer
                .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\"abc123\"}\n")
                .unwrap();
            line
        });

        let key = key();
        let signed = SignedTransaction::sign(&tx(&key), &key).unwrap();
        let tx_id = NodeClient::new(format!("127.0.0.1:{}", port))
            .submit(&signed)
            .unwrap();
        assert_eq!(tx_id, "abc123");
        let request = server.join().unwrap();
        assert!(request.contains("submit_tx"), "Request: {}", request);
    }

    #[test]
    fn fehlerantwort_wird_als_ablehnung_gemeldet() {
        let answer = "{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32001,\"message\":\"nonce too low\"}}";
        assert_eq!(parse_answer(answer), Err(SubmitError::Rejected("nonce too low".into())));
        assert!(matches!(parse_answer("{\"id\":1}"), Err(SubmitError::Protocol(_))));
    }
}
