// Copyright (c) 2026 Michael Wroblewski — Apache-2.0

use atc_storage::cas::{ContentAddress, ContentAddressVersion};
use atc_storage::chunking::{ChunkError, Chunker};
use atc_storage::retrieval::{StorageError, StorageRetrieval, StorageService};

#[test]
fn test_01_cas_determinism() {
    let data = b"Hello A-TownChain Storage!";
    let addr1 = ContentAddress::compute(data);
    let addr2 = ContentAddress::compute(data);
    assert_eq!(addr1, addr2);
    assert_eq!(addr1.to_hex(), addr2.to_hex());
}

#[test]
fn test_02_cas_hex_roundtrip() {
    let addr = ContentAddress::compute(b"Sample payload for hex serialization");
    let encoded = addr.to_hex();
    assert!(encoded.starts_with("b3:"));
    let parsed = ContentAddress::from_hex(&encoded).expect("Failed to parse BLAKE3 address");
    assert_eq!(addr, parsed);
    assert_eq!(parsed.version, ContentAddressVersion::Blake3V1);
}

#[test]
fn test_03_blake3_official_empty_vector() {
    let address = ContentAddress::compute(b"");
    assert_eq!(
        address.to_hex(),
        "b3:af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
    );
}

#[test]
fn test_04_blake3_official_abc_vector() {
    let address = ContentAddress::compute(b"abc");
    assert_eq!(
        address.to_hex(),
        "b3:6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
    );
}

#[test]
fn test_05_legacy_address_is_never_misread_as_blake3() {
    let legacy_hex = "00".repeat(32);
    let parsed = ContentAddress::from_hex(&legacy_hex).expect("legacy hex should remain parseable");
    assert_eq!(parsed.version, ContentAddressVersion::LegacyFnv1aV0);
    assert_eq!(parsed.to_hex(), format!("fnv1a-v0:{legacy_hex}"));
    assert!(ContentAddress::from_hex("sha256:".to_owned().as_str()).is_err());
}

#[test]
fn test_06_chunking_single_chunk() {
    let data = b"Small payload";
    let chunks = Chunker::chunk_data(data, 100).expect("Chunking failed");
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].index, 0);
    assert_eq!(chunks[0].data, data);
}

#[test]
fn test_07_chunking_multi_chunk() {
    let data = vec![0xAB; 25];
    let chunks = Chunker::chunk_data(&data, 10).expect("Chunking failed");
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0].data.len(), 10);
    assert_eq!(chunks[1].data.len(), 10);
    assert_eq!(chunks[2].data.len(), 5);
}

#[test]
fn test_08_chunking_empty_data() {
    let result = Chunker::chunk_data(&[], 10);
    assert_eq!(result, Err(ChunkError::EmptyBlob));
}

#[test]
fn test_09_chunking_reassemble_success() {
    let data = b"Reassembly test data split over multiple chunks";
    let chunks = Chunker::chunk_data(data, 8).unwrap();
    let reassembled = Chunker::reassemble(chunks).expect("Reassembly failed");
    assert_eq!(reassembled, data);
}

#[test]
fn test_10_chunking_reassemble_corrupted_chunk() {
    let data = b"Data to corrupt";
    let mut chunks = Chunker::chunk_data(data, 5).unwrap();
    chunks[0].data[0] ^= 0xFF;
    let result = Chunker::reassemble(chunks);
    assert!(matches!(result, Err(ChunkError::IntegrityMismatch { index: 0 })));
}

#[test]
fn test_11_storage_service_put_get_blob() {
    let mut store = StorageService::new(16);
    let data = b"Large blob stored across multiple 16-byte chunks in StorageService";
    let address = store.put_blob(data).expect("put_blob failed");
    assert!(store.has_blob(&address));
    assert_eq!(store.get_blob(&address).unwrap(), data);
    assert!(store.verify_integrity(&address).unwrap());
}

#[test]
fn test_12_storage_service_has_and_delete_blob() {
    let mut store = StorageService::new(32);
    let data = b"Temporary data for deletion test";
    let address = store.put_blob(data).unwrap();
    assert!(store.has_blob(&address));
    assert!(store.delete_blob(&address).unwrap());
    assert!(!store.has_blob(&address));
    assert_eq!(store.get_blob(&address), Err(StorageError::NotFound));
}

#[test]
fn test_13_storage_service_get_chunk_uses_manifest_index() {
    let mut store = StorageService::new(4);
    let blob_a = store.put_blob(b"AAAAabcd").unwrap();
    let blob_b = store.put_blob(b"abcdBBBB").unwrap();

    store.delete_blob(&blob_a).unwrap();

    let chunk = store.get_chunk(&blob_b, 0).unwrap();
    assert_eq!(chunk.index, 0);
    assert_eq!(chunk.data, b"abcd");
    assert_eq!(store.get_blob(&blob_b).unwrap(), b"abcdBBBB");
}

#[test]
fn test_14_shared_chunk_survives_other_blob_deletion() {
    let mut store = StorageService::new(4);
    let blob_a = store.put_blob(b"AAAAabcd").unwrap();
    let blob_b = store.put_blob(b"abcdBBBB").unwrap();

    assert!(store.delete_blob(&blob_a).unwrap());
    assert_eq!(store.get_blob(&blob_b).unwrap(), b"abcdBBBB");
    assert!(store.verify_integrity(&blob_b).unwrap());
}

#[test]
fn test_15_duplicate_put_does_not_leak_chunk_references() {
    let mut store = StorageService::new(4);
    let address = store.put_blob(b"abcdEFGH").unwrap();
    assert_eq!(store.put_blob(b"abcdEFGH").unwrap(), address);
    assert!(store.delete_blob(&address).unwrap());
    assert!(!store.has_blob(&address));
}

#[test]
fn test_16_delete_is_idempotent_for_missing_blob() {
    let mut store = StorageService::new(4);
    let address = ContentAddress::compute(b"missing");
    assert!(!store.delete_blob(&address).unwrap());
}

#[test]
fn test_17_legacy_fnv_address_recomputes_historical_digest() {
    let address = ContentAddress::compute_legacy(b"abc");
    assert_eq!(address.version, ContentAddressVersion::LegacyFnv1aV0);
    assert_eq!(
        address.to_hex(),
        "fnv1a-v0:e71fa2190541574b44320a82ae97ce3c94b5d72eb175382742ba07bca0e4f2ee"
    );
    assert!(address.matches_content(b"abc"));
    assert!(!address.matches_content(b"abd"));
}

#[test]
fn test_18_legacy_unprefixed_address_roundtrips_with_legacy_algorithm() {
    let legacy = ContentAddress::compute_legacy(b"historical blob");
    let parsed = ContentAddress::from_hex(&legacy.to_hex()[9..])
        .expect("unprefixed legacy address should parse");
    assert_eq!(parsed, legacy);
    assert!(parsed.matches_content(b"historical blob"));
}

#[test]
fn test_19_legacy_chunk_integrity_uses_legacy_digest() {
    use atc_storage::chunking::Chunk;

    let data = b"legacy chunk";
    let chunk = Chunk {
        index: 0,
        address: ContentAddress::compute_legacy(data),
        data: data.to_vec(),
    };
    let rebuilt = Chunker::reassemble(vec![chunk]).expect("legacy chunk should verify");
    assert_eq!(rebuilt, data);
}
