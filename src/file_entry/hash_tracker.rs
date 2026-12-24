use crate::record_modifier::Modifier;
use bitcoin::BlockHash;
use bitcoin::hashes::Hash;

pub(crate) struct Entry {
    pub(crate) modifier: Modifier,  
    pub(crate) block_hash: BlockHash 
}

impl From<Entry> for [u8; 33] {
    fn from(entry: Entry) -> Self {
        entry.into_array()
    }
}

impl Entry {
    const SIZE: usize = 33;

    // Create an array for writing to file.
    //
    // items:
    //  Modifer { op: 1 byte }
    //  BlockHash { sha256dHash: 32 bytes }
    //
    // memory layout:
    //  [1 bytes, 32 bytes] -> 33 bytes
    pub(crate) fn into_array(self) -> [u8; Self::SIZE] {
        let modifier: &[u8] = self.modifier.into();
        let block_hash = self.block_hash.to_byte_array();
 
        let mut entry = [0u8; Self::SIZE];
        entry[..1].copy_from_slice(modifier);
        entry[1..].copy_from_slice(&block_hash);

        entry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use bitcoin::hashes::sha256d;

    fn hash(array: [u8; 32]) -> sha256d::Hash { sha256d::Hash::from_byte_array(array) }

    #[test]
    fn into_array_trait() {
        let block_hash = BlockHash::from_byte_array(hash([0; 32]).to_byte_array());
        let modifier = Modifier::Remove;
        let entry = Entry {
            modifier,
            block_hash
        };

        let want = [0; 33];
        let got: [u8; 33] = entry.into();
        assert_eq!(got, want);
    }

    #[test]
    fn into_array() {
        let block_hash = BlockHash::from_byte_array(hash([0; 32]).to_byte_array());
        let modifier = Modifier::Remove;
        let entry = Entry {
            modifier,
            block_hash
        };

        let want = [0; 33];
        let got = entry.into_array();
        assert_eq!(got, want);
    }
}
