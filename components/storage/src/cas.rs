// Copyright (c) 2026 Michael Wroblewski — Apache-2.0
//! Versioned content-addressing using the standardized BLAKE3-256 digest.

use std::fmt;

/// On-disk / wire-format version for a content address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ContentAddressVersion {
    /// Historical unversioned FNV-derived address. Parse-only compatibility.
    LegacyFnv1aV0,
    /// BLAKE3-256 address, encoded as `b3:<64 lowercase hex characters>`.
    Blake3V1,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentAddress {
    pub version: ContentAddressVersion,
    pub digest: [u8; 32],
}

impl ContentAddress {
    /// Compute a new canonical BLAKE3-256 content address.
    pub fn compute(data: &[u8]) -> Self {
        Self {
            version: ContentAddressVersion::Blake3V1,
            digest: *blake3::hash(data).as_bytes(),
        }
    }

    /// Recompute the historical 256-bit FNV-derived address used before BLAKE3.
    /// This is retained only for validating and reading legacy content.
    pub fn compute_legacy(data: &[u8]) -> Self {
        let mut hash: u64 = 0xcbf29ce484222325;
        for &byte in data {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }

        let rotate_left = hash.rotate_left(17) ^ (data.len() as u64);
        let rotate_right = hash.rotate_right(31) ^ 0x9e3779b97f4a7c15;
        let fourth = hash ^ 0xa5a5a5a5a5a5a5a5;
        let mut digest = [0u8; 32];
        digest[0..8].copy_from_slice(&hash.to_be_bytes());
        digest[8..16].copy_from_slice(&rotate_left.to_be_bytes());
        digest[16..24].copy_from_slice(&rotate_right.to_be_bytes());
        digest[24..32].copy_from_slice(&fourth.to_be_bytes());

        Self {
            version: ContentAddressVersion::LegacyFnv1aV0,
            digest,
        }
    }

    /// Recompute an address using the algorithm encoded by its version.
    pub fn matches_content(&self, data: &[u8]) -> bool {
        let computed = match self.version {
            ContentAddressVersion::LegacyFnv1aV0 => Self::compute_legacy(data),
            ContentAddressVersion::Blake3V1 => Self::compute(data),
        };
        computed == *self
    }

    /// Encode the address with an explicit algorithm/version prefix.
    pub fn to_hex(&self) -> String {
        let prefix = match self.version {
            ContentAddressVersion::LegacyFnv1aV0 => "fnv1a-v0:",
            ContentAddressVersion::Blake3V1 => "b3:",
        };
        let mut encoded = String::with_capacity(prefix.len() + 64);
        encoded.push_str(prefix);
        for byte in self.digest {
            use fmt::Write;
            write!(&mut encoded, "{byte:02x}").expect("writing to String cannot fail");
        }
        encoded
    }

    /// Parse a versioned address. Unprefixed 64-character values are accepted
    /// only as the historical FNV-derived format; they are never interpreted
    /// as BLAKE3.
    pub fn from_hex(encoded: &str) -> Result<Self, String> {
        let (version, hex) = if let Some(hex) = encoded.strip_prefix("b3:") {
            (ContentAddressVersion::Blake3V1, hex)
        } else if let Some(hex) = encoded.strip_prefix("fnv1a-v0:") {
            (ContentAddressVersion::LegacyFnv1aV0, hex)
        } else if encoded.len() == 64 {
            (ContentAddressVersion::LegacyFnv1aV0, encoded)
        } else {
            return Err("Unbekannte Content-Address-Version".to_string());
        };

        if hex.len() != 64 || !hex.is_ascii() {
            return Err("Ungueltige Hex-Laenge".to_string());
        }

        let mut digest = [0u8; 32];
        for (index, byte) in digest.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16)
                .map_err(|error| error.to_string())?;
        }

        Ok(Self { version, digest })
    }
}

impl fmt::Display for ContentAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_hex())
    }
}
