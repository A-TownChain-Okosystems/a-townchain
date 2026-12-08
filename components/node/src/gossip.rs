// Copyright (c) 2026 Michael Wroblewski — Apache-2.0
//! Gossip-MVP (SCR-0118, F-139): pull-basierte Ketten-Synchronisation
//! zwischen Node-Instanzen ueber TCP. Wire-Protokoll: "STATUS" ->
//! "height best_hash"; "BLOCKS <from>" -> Blockliste (Bloecke mit ';',
//! Felder height/prev_hash/payload/hash mit '|'). Vor jeder Adoption wird
//! die Kandidaten-Kette VOLL verifiziert (Hashes, Hoehen, Verkettung) und
//! die Genesis-Bindung geprueft.
//! Ehrlichkeit: NUR Pull (kein Push an Peers), keine Periodik, keine
//! Signaturen, keine Auth/TLS, Devnet-Feldbreite: 64-Bit-Traversal von
//! ATC-HASH-001 TownHash-256 (SCR-0120), nicht kryptoanalysiert.

use crate::chain::{Block, Chain};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct SyncReport {
    pub adopted: bool,
    pub neue_hoehe: u64,
    pub grund: String,
}

/// Gossip-Dienst: Dauerdienst auf TCP, bedient STATUS und BLOCKS-Abfragen.
pub fn serve_gossip(addr: &str, kette: Arc<Mutex<Chain>>) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    for stream in listener.incoming() {
        let mut s = match stream {
            Ok(stream) => stream,
            Err(err) => {
                eprintln!("gossip accept error: {}", err);
                continue;
            }
        };
        let mut reader = match s.try_clone().map(BufReader::new) {
            Ok(reader) => reader,
            Err(err) => {
                eprintln!("gossip connection clone error: {}", err);
                continue;
            }
        };
        let mut line = String::new();
        if let Err(err) = reader.read_line(&mut line) {
            eprintln!("gossip request read error: {}", err);
            continue;
        }
        if line.len() > 64 * 1024 {
            eprintln!("gossip request too large: {} bytes", line.len());
            continue;
        }
        let befehl = line.trim().to_string();
        let k = match kette.lock() {
            Ok(k) => k,
            Err(_) => {
                return Err(std::io::Error::other("chain mutex poisoned"));
            }
        };
        if befehl == "STATUS" {
            writeln!(
                s,
                "{} {}",
                k.height(),
                crate::chain::hash_hex(&k.best_hash())
            )?;
        } else if let Some(rest) = befehl.strip_prefix("BLOCKS ") {
            let from: usize = rest.trim().parse().map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid BLOCKS offset")
            })?;
            let teile: Vec<String> = k
                .blocks_from(from)
                .iter()
                .map(|b| {
                    format!(
                        "{}|{}|{}|{}",
                        b.height,
                        crate::chain::hash_hex(&b.prev_hash),
                        b.payload,
                        crate::chain::hash_hex(&b.hash)
                    )
                })
                .collect();
            writeln!(s, "{}", teile.join(";"))?;
        } else {
            writeln!(s, "ERR")?;
        }
    }
    Ok(())
}

fn peer_antwort(peer_addr: &str, befehl: &str) -> Result<String, String> {
    let mut s =
        TcpStream::connect(peer_addr).map_err(|e| format!("connect {}: {}", peer_addr, e))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| format!("timeout: {}", e))?;
    s.write_all(
        format!(
            "{}
",
            befehl
        )
        .as_bytes(),
    )
    .map_err(|e| format!("send: {}", e))?;
    let mut line = String::new();
    BufReader::new(s)
        .read_line(&mut line)
        .map_err(|e| format!("recv: {}", e))?;
    Ok(line.trim().to_string())
}

/// Pull-Sync: holt den Peer-Status, zieht bei groesserer Hoehe die komplette
/// Kette und adoptiert sie NUR nach voller Verifikation und Genesis-Bindung.
pub fn sync_pull(
    kette: &mut Chain,
    peer_addr: &str,
    validator: Option<&dyn crate::import::ContainerValidator>,
) -> Result<SyncReport, String> {
    let antwort = peer_antwort(peer_addr, "STATUS")?;
    let peer_hoehe: u64 = antwort
        .split_whitespace()
        .next()
        .ok_or("Peer-STATUS leer")?
        .parse()
        .map_err(|e| format!("Peer-Hoehe unlesbar: {}", e))?;
    if peer_hoehe <= kette.height() {
        return Ok(SyncReport {
            adopted: false,
            neue_hoehe: kette.height(),
            grund: format!(
                "Peer-Hoehe {} <= eigene Hoehe {}",
                peer_hoehe,
                kette.height()
            ),
        });
    }
    let daten = peer_antwort(peer_addr, "BLOCKS 0")?;
    let bloecke = parse_bloecke(&daten)?;
    // Kein `*kette = kandidat` mehr: Adoption laeuft ueber den validierenden
    // Pfad. Ohne Validator wird nicht adoptiert (fail-closed, `I-001`).
    if kette.height() >= peer_hoehe {
        return Ok(SyncReport {
            adopted: false,
            neue_hoehe: kette.height(),
            grund: "Peer nicht laenger".to_string(),
        });
    }
    let vorher = kette.height();
    kette
        .adopt_verified(bloecke, validator)
        .map_err(|e| format!("Adoption verweigert: {e}"))?;
    let neue_hoehe = kette.height();
    let grund = format!(
        "adoptiert von {} (Hoehe {} -> {}) nach Payload-Pruefung",
        peer_addr, vorher, neue_hoehe
    );
    Ok(SyncReport {
        adopted: true,
        neue_hoehe,
        grund,
    })
}

#[cfg(test)]
pub(crate) mod test_support {
    use crate::import::{ContainerValidator, PayloadRejection};

    /// Nimmt jede Payload an — fuer Gossip-Tests, in denen es um Verkettung,
    /// Genesis-Bindung und Transport geht, nicht um Codeannahme.
    pub struct NurDaten;
    impl ContainerValidator for NurDaten {
        fn validate_block_payload(&self, payload: &str) -> Result<(), PayloadRejection> {
            if payload.starts_with("atcb:") || payload.starts_with("ATCB") {
                Err(PayloadRejection::new("block_payload", "P-002"))
            } else {
                Ok(())
            }
        }
    }

    pub struct Annehmen;
    impl ContainerValidator for Annehmen {
        fn validate_block_payload(&self, _payload: &str) -> Result<(), PayloadRejection> {
            Ok(())
        }
    }
}

fn parse_bloecke(daten: &str) -> Result<Vec<Block>, String> {
    if daten.is_empty() || daten == "ERR" {
        return Err("Peer lieferte keine Bloecke".to_string());
    }
    let mut out = Vec::new();
    for teil in daten.split(';') {
        let f: Vec<&str> = teil.split('|').collect();
        if f.len() != 4 {
            return Err(format!("Block-Feldzahl {} != 4", f.len()));
        }
        out.push(Block {
            height: f[0].parse().map_err(|e| format!("height: {}", e))?,
            prev_hash: crate::chain::parse_hash(f[1]).map_err(|e| format!("prev_hash: {}", e))?,
            payload: f[2].to_string(),
            hash: crate::chain::parse_hash(f[3]).map_err(|e| format!("hash: {}", e))?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bootstrap::Genesis;

    fn warte_auf_dienst(port: u16) {
        for _ in 0..50 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("Gossip-Dienst auf Port {} nicht erreichbar", port);
    }

    fn start_gossip(kette: Chain) -> u16 {
        let shared = Arc::new(Mutex::new(kette));
        let handler = Arc::clone(&shared);
        let probe = TcpListener::bind("127.0.0.1:0").expect("probe fehlgeschlagen");
        let port = probe.local_addr().expect("keine Adresse").port();
        drop(probe);
        std::thread::spawn(move || {
            let _ = serve_gossip(&format!("127.0.0.1:{}", port), handler);
        });
        warte_auf_dienst(port);
        port
    }

    #[test]
    fn sync_uebernimmt_laengere_kette() {
        let g = crate::bootstrap::Genesis::devnet();
        let mut a = Chain::from_genesis(&g);
        for p in ["tx-1", "tx-2", "tx-3"] {
            a.produce(p).expect("produce a");
        }
        let ziel = a.best_hash();
        let port = start_gossip(a);

        let mut b = Chain::from_genesis(&g);
        assert_eq!(b.height(), 0);
        let rep = sync_pull(
            &mut b,
            &format!("127.0.0.1:{}", port),
            Some(&crate::gossip::test_support::Annehmen),
        )
        .expect("sync fehlgeschlagen");
        assert!(rep.adopted, "Adoption erwartet: {}", rep.grund);
        assert_eq!(b.height(), 3);
        assert_eq!(
            b.best_hash(),
            ziel,
            "uebernommene Kette muss identisch sein"
        );
        assert!(b.verify().is_ok());
    }

    #[test]
    fn kuerzerer_peer_wird_nicht_adoptiert() {
        let g = crate::bootstrap::Genesis::devnet();
        let a = Chain::from_genesis(&g); // Hoehe 0
        let port = start_gossip(a);
        let mut b = Chain::from_genesis(&g);
        b.produce("eigener-block").expect("produce b");
        let alt = b.best_hash();
        let rep = sync_pull(
            &mut b,
            &format!("127.0.0.1:{}", port),
            Some(&crate::gossip::test_support::Annehmen),
        )
        .expect("sync fehlgeschlagen");
        assert!(
            !rep.adopted,
            "kuerzerer Peer darf nicht adoptieren: {}",
            rep.grund
        );
        assert_eq!(b.best_hash(), alt, "eigene Kette unangetastet");
    }

    #[test]
    fn gefaelschte_kette_wird_abgelehnt() {
        // Boeser Server: STATUS luegt Hoehe, BLOCKS liefert kaputte Hashes
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fehlgeschlagen");
        let port = listener.local_addr().expect("keine Adresse").port();
        std::thread::spawn(move || {
            for s in listener.incoming() {
                let mut s = match s {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let mut reader = BufReader::new(match s.try_clone() {
                    Ok(stream) => stream,
                    Err(_) => break,
                });
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                if line.trim() == "STATUS" {
                    if writeln!(s, "5 999").is_err() {
                        break;
                    }
                } else {
                    if writeln!(s, "0|111|gefaelscht|222;1|333|tx|444").is_err() {
                        break;
                    }
                }
            }
        });
        warte_auf_dienst(port);

        let g = crate::bootstrap::Genesis::devnet();
        let mut b = Chain::from_genesis(&g);
        let ergebnis = sync_pull(
            &mut b,
            &format!("127.0.0.1:{}", port),
            Some(&crate::gossip::test_support::Annehmen),
        );
        assert!(ergebnis.is_err(), "gefaelschte Kette muss abgelehnt werden");
        assert_eq!(b.height(), 0, "keine Adoption");
        assert!(b.verify().is_ok(), "eigene Kette bleibt valide");
    }

    #[test]
    fn genesis_abweichend_wird_abgelehnt() {
        let mut g2 = Genesis::devnet();
        g2.chain_name = "Andere Chain".to_string();
        let mut a = Chain::from_genesis(&g2);
        a.produce("fremde-tx").expect("produce a");
        let port = start_gossip(a);

        let g = crate::bootstrap::Genesis::devnet();
        let mut b = Chain::from_genesis(&g);
        let ergebnis = sync_pull(
            &mut b,
            &format!("127.0.0.1:{}", port),
            Some(&crate::gossip::test_support::Annehmen),
        );
        assert!(
            ergebnis.is_err(),
            "abweichende Genesis muss abgelehnt werden"
        );
        assert_eq!(b.height(), 0, "keine Adoption");
    }

    #[test]
    fn verbindungsfehler_ehrlich() {
        let g = crate::bootstrap::Genesis::devnet();
        let mut b = Chain::from_genesis(&g);
        assert!(sync_pull(
            &mut b,
            "127.0.0.1:1",
            Some(&crate::gossip::test_support::Annehmen)
        )
        .is_err());
    }
}

/// Ein Peer liefert eine strukturell einwandfreie Kette (Hashes, Hoehen,
/// Verkettung, Genesis) — aber mit einer Payload, die kein ausfuehrbarer
/// Container ist. Genau der frueher offene Weg (`*kette = kandidat`).
#[test]
fn manipulierter_peer_mit_gueltigen_hashes_wird_abgewiesen() {
    use std::net::TcpListener;

    let g = crate::bootstrap::Genesis::devnet();
    let genesis = Chain::from_genesis(&g).best().clone();
    let b1 = crate::chain::Block::build_for_test(1, genesis.hash, "state-root-1");
    let b2 = crate::chain::Block::build_for_test(2, b1.hash, "atcb:41544342");
    assert_eq!(b2.recompute_hash(), b2.hash, "Hash gueltig");

    let hoehe = 2u64;
    let best = b2.hash;
    let bloecke = format!(
        "{}|{}|{}|{};{}|{}|{}|{}",
        genesis.height,
        crate::chain::hash_hex(&genesis.prev_hash),
        genesis.payload,
        crate::chain::hash_hex(&genesis.hash),
        b1.height,
        crate::chain::hash_hex(&b1.prev_hash),
        b1.payload,
        crate::chain::hash_hex(&b1.hash),
    );
    let bloecke_alle = format!(
        "{};{}|{}|{}|{}",
        bloecke,
        b2.height,
        crate::chain::hash_hex(&b2.prev_hash),
        b2.payload,
        crate::chain::hash_hex(&b2.hash)
    );

    let probe = TcpListener::bind("127.0.0.1:0").expect("probe");
    let port = probe.local_addr().expect("addr").port();
    drop(probe);
    std::thread::spawn(move || {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind");
        for stream in listener.incoming() {
            let mut s = stream.expect("stream");
            let mut reader = std::io::BufReader::new(s.try_clone().expect("clone"));
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let antwort = if line.trim() == "STATUS" {
                format!("{} {}", hoehe, crate::chain::hash_hex(&best))
            } else {
                bloecke_alle.clone()
            };
            let _ = s.write_all(format!("{}\n", antwort).as_bytes());
        }
    });
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let mut lokal = Chain::from_genesis(&g);
    let (hoehe_vorher, hash_vorher) = (lokal.height(), lokal.best_hash());
    let ergebnis = sync_pull(
        &mut lokal,
        &format!("127.0.0.1:{}", port),
        Some(&test_support::NurDaten),
    );
    assert!(ergebnis.is_err(), "Adoption muss verweigert werden");
    assert_eq!(lokal.height(), hoehe_vorher, "Hoehe unveraendert");
    assert_eq!(lokal.best_hash(), hash_vorher, "Best-Hash unveraendert");
    lokal.verify().expect("lokale Kette bleibt gueltig");

    // Und ohne Validator ebenso wenig — fail-closed, nicht "permissiv".
    let ergebnis = sync_pull(&mut lokal, &format!("127.0.0.1:{}", port), None);
    assert!(ergebnis.is_err(), "ohne Validator keine Adoption");
    assert_eq!(lokal.height(), hoehe_vorher);
}
