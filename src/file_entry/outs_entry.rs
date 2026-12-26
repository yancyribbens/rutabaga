//! # OutsEntry
//!
//! Creates an entry for Outs (Output and Outpoint).
//!
//! items:
//!  OutPoint { tx_id,: 32 bytes, vout: 4 bytes }
//!  TxOut { value: 8 bytes, script_pukey: 34 bytes }
//!
//! memory layout:
//!  [32 bytes, 4 bytes, 8 bytes, 34 bytes] -> 78 bytes

use crate::record_modifier::Modifier;
use bitcoin::hashes::Hash;
use bitcoin::{OutPoint, TxOut};
use bitcoin::consensus::{encode, Decodable};
use bitcoin::consensus::encode::{deserialize, serialize};

pub(crate) struct Entry {
    pub(crate) outpoint: OutPoint,  
    pub(crate) output: TxOut
}

impl Entry {
    pub(crate) const SIZE: usize = 32 + 4 + 8 + 34;

    pub(crate) fn into_array(self) -> [u8; Self::SIZE] {
        let tx_id = self.outpoint.txid.to_byte_array();
        let vout = self.outpoint.vout.to_le_bytes();
        let value = self.output.value.to_sat().to_le_bytes();
        let script_bytes = self.output.script_pubkey.to_bytes();

        assert_eq!(script_bytes.len(), 34);

        let mut buf = [0; Self::SIZE];
        buf[0..32].copy_from_slice(&tx_id);
        buf[32..32 + 4].copy_from_slice(&vout);
        buf[36..36 + 8].copy_from_slice(&value);
        buf[44..].copy_from_slice(&script_bytes);

        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use bitcoin::hashes::sha256d;

    #[test]
    fn into_array_trait() {
    }

    #[test]
    fn into_array() {
    }
}
