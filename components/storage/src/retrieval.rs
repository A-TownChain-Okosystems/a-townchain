// Copyright (c) 2026 Michael Wroblewski — Apache-2.0
//! Retrieval interface and in-memory storage service implementation.

use crate::cas::ContentAddress;
use crate::chunking::{Chunk, ChunkError, Chunker};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    NotFound,
    ChunkError(ChunkError),
    CorruptedStorage,
    InvalidChunkSize,
}

pub trait StorageRetrieval {
    fn put_blob(&mut self, blob: &[u8]) -> Result<ContentAddress, StorageError>;
    fn get_blob(&self, address: &ContentAddress) -> Result<Vec<u8>, StorageError>;
    fn delete_blob(&mut self, address: &ContentAddress) -> Result<bool, StorageError>;
    fn has_blob(&self, address: &ContentAddress) -> bool;
    fn get_chunk(&self, address: &ContentAddress, index: usize) -> Result<Chunk, StorageError>;
    fn verify_integrity(&self, address: &ContentAddress) -> Result<bool, StorageError>;
}

pub struct StorageService {
    chunk_size: usize,
    blob_manifests: HashMap<ContentAddress, Vec<ContentAddress>>,
    // Store immutable chunk bytes, not a Chunk carrying a blob-specific index.
    // The same content chunk can occupy different indexes in different blobs.
    chunk_store: HashMap<ContentAddress, Vec<u8>>,
    chunk_ref_counts: HashMap<ContentAddress, usize>,
}

impl StorageService {
    pub fn new(chunk_size: usize) -> Self {
        Self {
            chunk_size: if chunk_size == 0 { 1024 } else { chunk_size },
            blob_manifests: HashMap::new(),
            chunk_store: HashMap::new(),
            chunk_ref_counts: HashMap::new(),
        }
    }
}

impl Default for StorageService {
    fn default() -> Self {
        Self::new(1024)
    }
}

impl StorageRetrieval for StorageService {
    fn put_blob(&mut self, blob: &[u8]) -> Result<ContentAddress, StorageError> {
        let root_addr = ContentAddress::compute(blob);
        let chunks = Chunker::chunk_data(blob, self.chunk_size)
            .map_err(StorageError::ChunkError)?;

        // Repeated puts of the same blob must not create duplicate manifest
        // references or leak reference counts.
        if self.blob_manifests.contains_key(&root_addr) {
            let existing = self.get_blob(&root_addr)?;
            return if existing == blob {
                Ok(root_addr)
            } else {
                Err(StorageError::CorruptedStorage)
            };
        }

        // Validate all existing content-address entries before mutating state.
        let mut increments: HashMap<ContentAddress, usize> = HashMap::new();
        for chunk in &chunks {
            if let Some(existing) = self.chunk_store.get(&chunk.address) {
                if existing != &chunk.data {
                    return Err(StorageError::CorruptedStorage);
                }
            }
            let increment = increments.entry(chunk.address.clone()).or_insert(0);
            *increment = increment
                .checked_add(1)
                .ok_or(StorageError::CorruptedStorage)?;
        }

        // Check every counter before mutating either the chunk store or manifest.
        for (chunk_address, increment) in &increments {
            self.chunk_ref_counts
                .get(chunk_address)
                .copied()
                .unwrap_or(0)
                .checked_add(*increment)
                .ok_or(StorageError::CorruptedStorage)?;
        }

        let manifest: Vec<ContentAddress> =
            chunks.iter().map(|chunk| chunk.address.clone()).collect();

        for chunk in chunks {
            self.chunk_store
                .entry(chunk.address.clone())
                .or_insert(chunk.data);
            let count = self.chunk_ref_counts.entry(chunk.address).or_insert(0);
            *count += 1;
        }

        self.blob_manifests.insert(root_addr.clone(), manifest);
        Ok(root_addr)
    }

    fn get_blob(&self, address: &ContentAddress) -> Result<Vec<u8>, StorageError> {
        let manifest = self.blob_manifests.get(address).ok_or(StorageError::NotFound)?;
        let mut chunks = Vec::with_capacity(manifest.len());

        for (index, chunk_address) in manifest.iter().enumerate() {
            let data = self
                .chunk_store
                .get(chunk_address)
                .ok_or(StorageError::ChunkError(ChunkError::MissingChunk { index }))?;
            chunks.push(Chunk {
                index,
                address: chunk_address.clone(),
                data: data.clone(),
            });
        }

        let blob = Chunker::reassemble(chunks).map_err(StorageError::ChunkError)?;
        if !address.matches_content(&blob) {
            return Err(StorageError::CorruptedStorage);
        }
        Ok(blob)
    }

    fn delete_blob(&mut self, address: &ContentAddress) -> Result<bool, StorageError> {
        let Some(manifest) = self.blob_manifests.get(address) else {
            return Ok(false);
        };

        // Aggregate repeated references within one manifest and validate the
        // entire decrement before changing any state (all-or-nothing deletion).
        let mut decrements: HashMap<ContentAddress, usize> = HashMap::new();
        for chunk_address in manifest {
            *decrements.entry(chunk_address.clone()).or_insert(0) += 1;
        }

        for (chunk_address, decrement) in &decrements {
            let current = self
                .chunk_ref_counts
                .get(chunk_address)
                .copied()
                .ok_or(StorageError::CorruptedStorage)?;
            if current < *decrement || !self.chunk_store.contains_key(chunk_address) {
                return Err(StorageError::CorruptedStorage);
            }
        }

        self.blob_manifests.remove(address);
        for (chunk_address, decrement) in decrements {
            let current = self.chunk_ref_counts[&chunk_address];
            if current == decrement {
                self.chunk_ref_counts.remove(&chunk_address);
                self.chunk_store.remove(&chunk_address);
            } else {
                self.chunk_ref_counts
                    .insert(chunk_address, current - decrement);
            }
        }

        Ok(true)
    }

    fn has_blob(&self, address: &ContentAddress) -> bool {
        self.blob_manifests.contains_key(address)
    }

    fn get_chunk(&self, address: &ContentAddress, index: usize) -> Result<Chunk, StorageError> {
        let manifest = self.blob_manifests.get(address).ok_or(StorageError::NotFound)?;
        let chunk_address = manifest
            .get(index)
            .ok_or(StorageError::ChunkError(ChunkError::MissingChunk { index }))?;
        let data = self
            .chunk_store
            .get(chunk_address)
            .ok_or(StorageError::ChunkError(ChunkError::MissingChunk { index }))?;

        if !chunk_address.matches_content(data) {
            return Err(StorageError::ChunkError(ChunkError::IntegrityMismatch { index }));
        }

        Ok(Chunk {
            index,
            address: chunk_address.clone(),
            data: data.clone(),
        })
    }

    fn verify_integrity(&self, address: &ContentAddress) -> Result<bool, StorageError> {
        self.get_blob(address).map(|_| true)
    }
}
