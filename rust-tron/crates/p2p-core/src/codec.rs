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

        // Decode message
        let message = Message::decode(&frame_data)?;
        Ok(Some(message))
    }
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
}
