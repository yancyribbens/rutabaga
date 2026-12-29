//! # ConsensusEncodingFile
//!
//! Read/write anything that can be consensus Encoded/Decoded.

use bitcoin::{OutPoint, TxOut};
use std::path::Path;

use std::fs::File;
use std::io::prelude::*;

use crate::file_entry::outs_entry;

use bitcoin::encoding::{encode_to_writer, decode_from_read, Decode};
use bitcoin::encoding::error::ReadError;
use std::io::BufReader;

use log::{debug, info};

use crate::outs_file::outs_entry::Outs;

pub struct EncodingFile {
    pub file: File,
}

impl EncodingFile {
}

#[cfg(test)]
mod tests {
}
