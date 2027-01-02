//! # ConsensusEncodingFile
//!
//! Read/write anything that can be consensus Encoded/Decoded.

use std::path::Path;

use std::fs::File;
use std::io::prelude::*;

use bitcoin::encoding::{encode_to_writer, decode_from_read, Encode, Decode};
use bitcoin::encoding::error::ReadError;
use std::io::BufReader;

use log::{debug, info};

#[derive(Debug)]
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

    pub fn read_to_lambda<T: Decode, L>(&mut self, mut lambda: L) -> u32 
    where
        L: FnMut(T) -> (),
    {
        let mut len: u32 = 0;

        self.file.rewind().unwrap();
        let read_stream = self.file.try_clone().unwrap();
        let mut reader = BufReader::new(read_stream);
        loop {
            // TODO the ReadError can better describe if it was EoF.
            // If EoF break normally, otherwise panic or error.
            let read: Result<T, ReadError<_>> = decode_from_read::<T, _>(&mut reader); 
            match read {
                Ok(r) => {
                    lambda(r);
                    len += 1;
                }
                Err(_) => {
                    break;
                }
            }
        }
        len
    }

    // read a list of entries from file
    // TODO rename to read_to_vec
    // or possibly change this to take a closure that gets run for each item
    pub fn read<T: Decode>(&mut self) -> Vec<T> {
        let mut items: Vec<T> = vec![];

        self.file.rewind().unwrap();
        let read_stream = self.file.try_clone().unwrap();
        let mut reader = BufReader::new(read_stream);
        loop {
            // TODO the ReadError can better describe if it was EoF.
            // If EoF break normally, otherwise panic or error.
            let read: Result<T, ReadError<_>> = decode_from_read::<T, _>(&mut reader); 
            match read {
                Ok(out) => {
                    items.push(out);
                }
                Err(_) => {
                    break;
                }
            }
        }
        items
    }

    // Write type to file.
    pub fn write_item<T: Encode>(&mut self, item: T) {
        encode_to_writer(&item, &self.file).unwrap()
    }

    // append a list of entries to file
    pub fn write_items<T: Encode>(&mut self, items: Vec<T>) {
        items.into_iter().for_each(|item| self.write_item(item))
    }

    pub fn write_unique_item<T: Encode + Decode + std::cmp::PartialEq + std::fmt::Debug>(&mut self, item: T) {
        info!("write entry: {:?}", item);
        let stored_outs: Vec<_> = self.read();
        let duplicate = stored_outs.contains(&item);

        if !duplicate {
            self.write_item(item);
        } else {
            debug!("found duplicate, not recording");
        }
    }

    pub fn write_unique_items<T: Encode + Decode + std::cmp::PartialEq + std::fmt::Debug>(&mut self, items: Vec<T>) {
        items.into_iter().for_each(|item| self.write_unique_item(item))
    }
}

#[cfg(test)]
mod tests {
}
