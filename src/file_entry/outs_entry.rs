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

use bitcoin::{OutPoint, TxOut};

use bitcoin::encoding::Decode;
use bitcoin::encoding;
use bitcoin::script::ScriptEncoder;

use bitcoin::amount::AmountEncoder;

use crate::file_entry::outs_entry::encoding::Encoder2;

type OutsInnerDecoder = encoding::Decoder2<
    bitcoin::transaction::OutPointDecoder,
    bitcoin::transaction::TxOutDecoder,
>;

/// The Decoder for [`Outs`].
#[derive(Default)]
pub struct OutsDecoder(OutsInnerDecoder);

impl encoding::Decoder for OutsDecoder {
    type Output = Outs;
    type Error = OutsDecoderError;

    #[inline]
    fn push_bytes(&mut self, bytes: &mut &[u8]) -> Result<encoding::DecoderStatus, OutsDecoderError> {
        self.0.push_bytes(bytes).map_err(OutsDecoderError)
    }

    #[inline]
    fn end(self) -> Result<Self::Output, Self::Error> {
        let (outpoint, output) = self.0.end().map_err(OutsDecoderError)?;
        Ok(Outs  { outpoint, output })
    }

    #[inline]
    fn read_limit(&self) -> usize { self.0.read_limit() }
}

impl Decode for Outs {
    type Decoder = OutsDecoder;
    fn decoder() -> Self::Decoder {
        OutsDecoder(encoding::Decoder2::new(
            bitcoin::transaction::OutPointDecoder::new(),
            bitcoin::transaction::TxOutDecoder::new(),
        ))
    }
}

/// An error consensus decoding a [`AddressDecoderError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsDecoderError(<OutsInnerDecoder as encoding::Decoder>::Error);

#[derive(Debug, PartialEq)]
pub struct Outs {
    pub outpoint: OutPoint,  
    pub output: TxOut
}

impl encoding::Encode for Outs {
    type Encoder<'e>
        = OutsEncoder<'e>
    where
        Self: 'e;

    fn encoder(&self) -> Self::Encoder<'_> {
        let enc = encoding::Encoder2::new(
            self.outpoint.encoder(),
            self.output.encoder()
        );
        OutsEncoder::new(enc)
    }
}

encoding::encoder_newtype! {
    // The encoder for the [`Outs`] type.
    pub struct OutsEncoder<'e>(encoding::Encoder2<
        bitcoin::transaction::OutPointEncoder<'e>,
        //bitcoin::transaction::TxOutEncoder<'e>
        encoding::Encoder2<AmountEncoder<'e>, ScriptEncoder<'e>>
    >);
}
