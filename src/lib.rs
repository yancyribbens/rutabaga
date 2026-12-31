pub mod hash_tracker;
pub mod file_entry;
pub mod outs_file;
pub mod spent_file;
pub mod record_modifier;
pub mod consensus_encoding_file;

#[cfg(test)]
mod tests {
    use bitcoin::consensus::Decodable;
    use crate::file_entry::outs_entry::Outs;
    use bitcoin::{OutPoint, TxOut};
    use std::fs;

    pub fn get_transaction(file: &str) -> bitcoin::Transaction {
        let file = format!("tests/transaction_{file}.bin");
        let tx_data = fs::read(file).unwrap();
        Decodable::consensus_decode(&mut tx_data.as_slice()).unwrap()
    }

    pub fn outs_from_tx(tx: &bitcoin::Transaction) -> Vec<Outs> {
        let mut ret = vec![];
        for (i, output) in tx.output.iter().enumerate() {
            let vout: u32 = i.try_into().unwrap();
            let outpoint: OutPoint = OutPoint { txid: tx.compute_txid(), vout };
            let out = Outs { outpoint, output: output.clone() }; 
            ret.push(out);
        }
        ret
    }
}
