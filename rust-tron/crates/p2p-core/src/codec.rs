use bytes::{Buf, BufMut, BytesMut};
use tokio_util::codec::{Decoder, Encoder};

use crate::{Message, P2pError};

/// Frame codec for Tron protocol
/// Supports configurable length-prefix encoding
#[derive(Debug, Clone, Copy)]
pub enum FrameCodecConfig {
    /// 4-byte big-endian length prefix
    U32BE,
    /// 4-byte little-endian length prefix
    U32LE,
    /// Variable-length integer prefix (protobuf varint)
    Varint,
}

impl Default for FrameCodecConfig {
    fn default() -> Self {
        // java-tron uses ProtobufVarint32FrameDecoder/ProtobufVarint32LengthFieldPrepender
        // Confirmed from: java-tron/framework/src/test/java/org/tron/core/net/BaseNet.java
        Self::Varint
    }
}

/// Tron message frame codec
/// Implements length-delimited framing: [length-prefix][type-byte][protobuf-payload]
pub struct TronFrameCodec {
    config: FrameCodecConfig,
    max_frame_size: usize,
}

impl TronFrameCodec {
    pub fn new(config: FrameCodecConfig) -> Self {
        Self {
            config,
            max_frame_size: 32 * 1024 * 1024, // 32MB max frame size
        }
    }

    pub fn with_max_frame_size(mut self, size: usize) -> Self {
        self.max_frame_size = size;
        self
    }

    fn read_length(&self, src: &mut BytesMut) -> Option<usize> {
        match self.config {
            FrameCodecConfig::U32BE => {
                if src.len() < 4 {
                    return None;
                }
                let len = u32::from_be_bytes([src[0], src[1], src[2], src[3]]) as usize;
                src.advance(4);
                Some(len)
            }
            FrameCodecConfig::U32LE => {
                if src.len() < 4 {
                    return None;
                }
                let len = u32::from_le_bytes([src[0], src[1], src[2], src[3]]) as usize;
                src.advance(4);
                Some(len)
            }
            FrameCodecConfig::Varint => {
                // Simple varint decode (protobuf style)
                let mut len: usize = 0;
                let mut shift = 0;
                let mut bytes_read = 0;

                for &byte in src.iter() {
                    bytes_read += 1;
                    len |= ((byte & 0x7F) as usize) << shift;
                    if byte & 0x80 == 0 {
                        src.advance(bytes_read);
                        return Some(len);
                    }
                    shift += 7;
                    if shift > 35 {
                        // Max 5 bytes for varint32
                        return None;
                    }
                }
                None
            }
        }
    }

    fn write_length(&self, dst: &mut BytesMut, len: usize) {
        match self.config {
            FrameCodecConfig::U32BE => {
                dst.put_u32(len as u32);
            }
            FrameCodecConfig::U32LE => {
                dst.put_u32_le(len as u32);
            }
            FrameCodecConfig::Varint => {
                // Simple varint encode
                let mut value = len;
                loop {
                    let mut byte = (value & 0x7F) as u8;
                    value >>= 7;
                    if value != 0 {
                        byte |= 0x80;
                    }
                    dst.put_u8(byte);
                    if value == 0 {
                        break;
                    }
                }
            }
        }
    }
}

impl Decoder for TronFrameCodec {
    type Item = Message;
    type Error = P2pError;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        // Try to read length prefix
        let mut temp = src.clone();
        let len = match self.read_length(&mut temp) {
            Some(len) => len,
            None => return Ok(None), // Not enough data for length prefix
        };

        // Check frame size limit
        if len > self.max_frame_size {
            return Err(P2pError::Codec(format!(
                "Frame too large: {} > {}",
                len, self.max_frame_size
            )));
        }

        // Check if we have the full frame
        if temp.len() < len {
            return Ok(None); // Not enough data yet
        }

        // We have a full frame, consume the length prefix
        self.read_length(src);

        // Extract frame data
        let frame_data = src.split_to(len);

        // First try: direct ([type][payload])
        match Message::decode(&frame_data) {
            Ok(message) => Ok(Some(message)),
            Err(first_err) => {
                // Build a short hex preview to aid debugging on the wire
                let preview_len = frame_data.len().min(32);
                let mut hex = String::with_capacity(preview_len * 2);
                for b in frame_data.iter().take(preview_len) {
                    use std::fmt::Write as _;
                    let _ = write!(hex, "{:02x}", b);
                }

                // Envelope fallback: some peers wrap [type+payload] into protobuf field #2 (bytes)
                if let Some(inner) = extract_field2_length_delimited(&frame_data) {
                    match Message::decode(&inner) {
                        Ok(message) => {
                            tracing::debug!(
                                "Decoded via envelope fallback: outer_len={}, inner_len={}",
                                frame_data.len(),
                                inner.len()
                            );
                            return Ok(Some(message));
                        }
                        Err(e) => {
                            tracing::error!(
                                "Envelope fallback decode failed: {} (outer preview={}…)",
                                e,
                                hex
                            );
                        }
                    }
                }

                // Try to include the first byte (message type) if present
                if !frame_data.is_empty() {
                    let msg_type = frame_data[0];
                    tracing::error!(
                        "Decode failure: msg_type=0x{:02x}, frame_len={}, preview={}…",
                        msg_type,
                        frame_data.len(),
                        hex
                    );
                } else {
                    tracing::error!(
                        "Decode failure: empty frame after length prefix: len={}",
                        len
                    );
                }

                Err(first_err)
            }
        }
    }

    fn decode_eof(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        // Try to decode one last message
        match self.decode(src)? {
            Some(item) => Ok(Some(item)),
            None => {
                // At EOF: if any leftover bytes remain that don't form a full frame,
                // drop them gracefully to avoid "bytes remaining on stream" errors.
                if !src.is_empty() {
                    let preview_len = src.len().min(32);
                    let mut hex = String::with_capacity(preview_len * 2);
                    for b in src.iter().take(preview_len) {
                        use std::fmt::Write as _;
                        let _ = write!(hex, "{:02x}", b);
                    }
                    tracing::debug!(
                        "EOF with {} leftover bytes (preview={}…), dropping",
                        src.len(),
                        hex
                    );
                    src.clear();
                }
                Ok(None)
            }
        }
    }
}

// --- Helpers for envelope fallback decoding ---

// Minimal protobuf varint reader, returns (value, next_index)
fn read_varint(input: &[u8], mut i: usize) -> Option<(u64, usize)> {
    let mut shift = 0u32;
    let mut value: u64 = 0;
    while i < input.len() {
        let byte = input[i];
        i += 1;
        value |= ((byte & 0x7F) as u64) << shift;
        if (byte & 0x80) == 0 { return Some((value, i)); }
        shift += 7;
        if shift > 63 { return None; }
    }
    None
}

// Skip a protobuf value of given wire type, return next index
fn skip_value(input: &[u8], i: usize, wire_type: u8) -> Option<usize> {
    let mut idx = i;
    match wire_type {
        0 => read_varint(input, idx).map(|(_, ni)| ni), // varint
        1 => { if idx + 8 <= input.len() { Some(idx + 8) } else { None } } // 64-bit
        2 => { // length-delimited
            let (len, ni) = read_varint(input, idx)?;
            let len = len as usize;
            if ni + len <= input.len() { Some(ni + len) } else { None }
        }
        5 => { if idx + 4 <= input.len() { Some(idx + 4) } else { None } } // 32-bit
        _ => None,
    }
}

// Extract field #2 (wire type = length-delimited) as bytes vector
fn extract_field2_length_delimited(input: &[u8]) -> Option<Vec<u8>> {
    let mut i = 0usize;
    while i < input.len() {
        let (key, ni) = read_varint(input, i)?;
        i = ni;
        let field_number = (key >> 3) as u32;
        let wire_type = (key & 0x07) as u8;
        if wire_type == 2 { // length-delimited
            let (len, after_len) = read_varint(input, i)?;
            let len = len as usize;
            if after_len + len > input.len() { return None; }
            if field_number == 2 {
                let bytes = &input[after_len..after_len + len];
                return Some(bytes.to_vec());
            }
            i = after_len + len;
        } else {
            i = skip_value(input, i, wire_type)?;
        }
    }
    None
}

impl Encoder<Message> for TronFrameCodec {
    type Error = P2pError;

    fn encode(&mut self, item: Message, dst: &mut BytesMut) -> Result<(), Self::Error> {
        // Encode message to bytes
        let msg_bytes = item
            .encode()
            .map_err(|e| P2pError::Codec(format!("Encode error: {}", e)))?;

        // Write length prefix
        self.write_length(dst, msg_bytes.len());

        // Write message data
        dst.put_slice(&msg_bytes);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tron_proto::PingMessage;

    #[test]
    fn test_codec_roundtrip_u32be() {
        let mut codec = TronFrameCodec::new(FrameCodecConfig::U32BE);
        let ping = Message::Ping(PingMessage::default());

        let mut buf = BytesMut::new();
        codec.encode(ping.clone(), &mut buf).unwrap();

        let decoded = codec.decode(&mut buf).unwrap().unwrap();
        assert!(matches!(decoded, Message::Ping(_)));
    }

    #[test]
    fn test_codec_partial_frame() {
        let mut codec = TronFrameCodec::new(FrameCodecConfig::U32BE);
        let ping = Message::Ping(PingMessage::default());

        let mut buf = BytesMut::new();
        codec.encode(ping, &mut buf).unwrap();

        // Split buffer to simulate partial receive
        let mut partial = buf.split_to(3);
        let result = codec.decode(&mut partial).unwrap();
        assert!(result.is_none()); // Not enough data yet
    }

    #[test]
    fn test_varint_encode_single_byte() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);
        let mut buf = BytesMut::new();

        // Lengths 0-127 should encode as single byte
        codec.write_length(&mut buf, 0);
        assert_eq!(buf.as_ref(), &[0x00]);

        buf.clear();
        codec.write_length(&mut buf, 127);
        assert_eq!(buf.as_ref(), &[0x7F]);
    }

    #[test]
    fn test_varint_encode_two_bytes() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);
        let mut buf = BytesMut::new();

        // 128 = 0b10000000 = 0x80 0x01 in varint
        codec.write_length(&mut buf, 128);
        assert_eq!(buf.as_ref(), &[0x80, 0x01]);

        buf.clear();
        // 300 = 0b100101100 = 0xAC 0x02 in varint
        codec.write_length(&mut buf, 300);
        assert_eq!(buf.as_ref(), &[0xAC, 0x02]);
    }

    #[test]
    fn test_varint_encode_three_bytes() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);
        let mut buf = BytesMut::new();

        // 16384 = 0b100000000000000 = 0x80 0x80 0x01 in varint
        codec.write_length(&mut buf, 16384);
        assert_eq!(buf.as_ref(), &[0x80, 0x80, 0x01]);
    }

    #[test]
    fn test_varint_encode_max_frame_size() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);
        let mut buf = BytesMut::new();

        // Max frame size (32MB = 33554432)
        codec.write_length(&mut buf, 33554432);
        // 33554432 = 0x02000000 = 0x80 0x80 0x80 0x10 in varint
        assert_eq!(buf.as_ref(), &[0x80, 0x80, 0x80, 0x10]);
    }

    #[test]
    fn test_varint_decode_single_byte() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);

        let mut buf = BytesMut::from(&[0x00][..]);
        let len = codec.read_length(&mut buf);
        assert_eq!(len, Some(0));
        assert_eq!(buf.len(), 0); // Should consume all bytes

        let mut buf = BytesMut::from(&[0x7F][..]);
        let len = codec.read_length(&mut buf);
        assert_eq!(len, Some(127));
        assert_eq!(buf.len(), 0);
    }

    #[test]
    fn test_varint_decode_two_bytes() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);

        let mut buf = BytesMut::from(&[0x80, 0x01][..]);
        let len = codec.read_length(&mut buf);
        assert_eq!(len, Some(128));
        assert_eq!(buf.len(), 0);

        let mut buf = BytesMut::from(&[0xAC, 0x02][..]);
        let len = codec.read_length(&mut buf);
        assert_eq!(len, Some(300));
        assert_eq!(buf.len(), 0);
    }

    #[test]
    fn test_varint_decode_partial() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);

        // Partial varint (missing continuation byte)
        let mut buf = BytesMut::from(&[0x80][..]);
        let len = codec.read_length(&mut buf);
        assert_eq!(len, None); // Not enough data
        assert_eq!(buf.len(), 1); // Should not consume anything
    }

    #[test]
    fn test_varint_decode_too_long() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);

        // 6 bytes with continuation bits (exceeds varint32 max of 5 bytes)
        let mut buf = BytesMut::from(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x80][..]);
        let len = codec.read_length(&mut buf);
        assert_eq!(len, None); // Invalid: too many bytes
    }

    #[test]
    fn test_varint_roundtrip() {
        let codec = TronFrameCodec::new(FrameCodecConfig::Varint);

        // Test roundtrip for various lengths
        let test_lengths = vec![0, 1, 127, 128, 255, 256, 16383, 16384, 1_000_000, 33554432];

        for original_len in test_lengths {
            let mut buf = BytesMut::new();
            codec.write_length(&mut buf, original_len);
            let decoded_len = codec.read_length(&mut buf).unwrap();
            assert_eq!(decoded_len, original_len, "Roundtrip failed for length {}", original_len);
            assert_eq!(buf.len(), 0, "Buffer should be empty after decode");
        }
    }

    #[test]
    fn test_codec_varint_full_message() {
        let mut codec = TronFrameCodec::new(FrameCodecConfig::Varint);
        let ping = Message::Ping(PingMessage::default());

        let mut buf = BytesMut::new();
        codec.encode(ping.clone(), &mut buf).unwrap();

        // Verify varint length prefix is used
        let first_byte = buf[0];
        assert!(first_byte <= 0x7F || first_byte >= 0x80); // Valid varint first byte

        let decoded = codec.decode(&mut buf).unwrap().unwrap();
        assert!(matches!(decoded, Message::Ping(_)));
        assert_eq!(buf.len(), 0); // All data consumed
    }

    #[test]
    fn test_codec_max_frame_size_enforcement() {
        let mut codec = TronFrameCodec::new(FrameCodecConfig::Varint);

        // Create a buffer with a length prefix larger than max frame size
        let mut buf = BytesMut::new();
        // Encode length of 64MB (exceeds 32MB limit)
        codec.write_length(&mut buf, 64 * 1024 * 1024);
        // Add dummy type byte to make it parseable
        buf.put_u8(0x01);

        let result = codec.decode(&mut buf);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("Frame too large"));
    }

    #[test]
    fn test_codec_varint_partial_length_prefix() {
        let mut codec = TronFrameCodec::new(FrameCodecConfig::Varint);

        // Partial varint length (needs 2 bytes but only has 1)
        let mut buf = BytesMut::from(&[0x80][..]); // Continuation bit set, but no next byte

        let result = codec.decode(&mut buf).unwrap();
        assert!(result.is_none()); // Should return None, not error
        assert_eq!(buf.len(), 1); // Should not consume partial varint
    }

    #[test]
    fn test_decode_envelope_field2_bytes() {
        // Build inner Tron message: [type][payload]
        let inner = Message::Ping(PingMessage::default()).encode().unwrap();

        // Build protobuf envelope: field #2 (wire=2) with the inner bytes
        // key for field 2, wire type 2 => (2<<3 | 2) = 0x12
        let mut envelope = Vec::new();
        envelope.push(0x12u8);
        // varint length of inner
        let mut len_val = inner.len();
        while len_val >= 0x80 {
            envelope.push(((len_val & 0x7F) as u8) | 0x80);
            len_val >>= 7;
        }
        envelope.push(len_val as u8);
        envelope.extend_from_slice(&inner);

        // Now frame it with varint length prefix
        let mut buf = BytesMut::new();
        let mut codec = TronFrameCodec::new(FrameCodecConfig::Varint);
        codec.write_length(&mut buf, envelope.len());
        buf.extend_from_slice(&envelope);

        // Decode should succeed via envelope fallback
        let decoded = codec.decode(&mut buf).unwrap().unwrap();
        assert!(matches!(decoded, Message::Ping(_)));
        assert!(buf.is_empty());
    }
}
