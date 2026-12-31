//! # ConsensusEncodingFile
//!
//! Read/write anything that can be consensus Encoded/Decoded.

use bitcoin::{OutPoint, TxOut};
use std::path::Path;

use std::fs::File;
use std::io::prelude::*;

use crate::file_entry::outs_entry;

use bitcoin::encoding::{encode_to_writer, decode_from_read, Encode, Decode};
use bitcoin::encoding::error::ReadError;
use std::io::BufReader;

use log::{debug, info};

use self::outs_entry::Outs;

pub struct EncodingFile {
    pub file: File,
}

impl EncodingFile {
    pub fn new(path: &Path) -> Self {
        debug!("Loading OutsFile {:?}", path);
        let file =
            std::fs::File::options().read(true).create(true).append(true).open(path).unwrap();
        Self { file }
    }

    pub fn len<T: Decode>(&mut self) -> usize {
        self.read::<T>().len()
    }

    pub fn is_empty<T: Decode>(&mut self) -> bool {
        self.read::<T>().len() == 0
    }

    // read a list of entries from file
    pub fn read<T: Decode>(&mut self) -> Vec<T> {
        let mut outs: Vec<T> = vec![];

        self.file.rewind().unwrap();
        let read_stream = self.file.try_clone().unwrap();
        let mut reader = BufReader::new(read_stream);
        loop {
            // TODO the ReadError can better describe if it was EoF.
            // If EoF break normally, otherwise panic or error.
            let read: Result<T, ReadError<_>> = decode_from_read::<T, _>(&mut reader); 
            match read {
                Ok(out) => {
                    outs.push(out);
                }
                Err(_) => {
                    break;
                }
            }
        }
        outs
    }

    // Write type to file.
    pub fn write_item<T: Encode>(&mut self, item: T) {
        encode_to_writer(&item, &self.file).unwrap()
    }

    // append a list of entries to file
    pub fn write_items<T: Encode>(&mut self, items: Vec<T>) {
        items.into_iter().for_each(|item| self.write_item(item))
    }

    pub fn write_unique_item<T: Encode + Decode + std::cmp::PartialEq>(&mut self, item: T) {
        //info!("write entry: {:?} {:?}", outpoint, output);
        let stored_outs: Vec<_> = self.read();
        let duplicate = stored_outs.contains(&item);

        if !duplicate {
            self.write_item(item);
        } else {
            debug!("found duplicate, not recording");
        }
    }

    pub fn write_unique_items<T: Encode + Decode + std::cmp::PartialEq>(&mut self, items: Vec<T>) {
        items.into_iter().for_each(|item| self.write_unique_item(item))
    }
}

#[cfg(test)]
mod tests {
}
