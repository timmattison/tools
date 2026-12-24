//! The packets of the Distributed Display Protocol (DDP), which carry one frame
//! of pixels to an LED matrix.
//!
//! WLED accepts DDP on UDP port [`PORT`]. A frame is too long for one packet, so
//! each packet holds a part of the frame and the place of that part. The last
//! packet has the push flag, which tells the matrix to show the frame.
//!
//! This module only makes the bytes. It opens no socket.
//!
//! # The header
//!
//! | Bytes | Value |
//! | --- | --- |
//! | 0 | the flags: version 1, and the push flag in the last packet |
//! | 1 | the sequence number. 0 means that the sender gives none |
//! | 2 | the type of the data: RGB |
//! | 3 | the output: 1 is the default output |
//! | 4 to 7 | the offset of the data in the frame, big-endian |
//! | 8 to 9 | the length of the data, big-endian |

/// The UDP port on which WLED accepts DDP.
pub const PORT: u16 = 4048;

/// The largest number of data bytes in one packet. It is 480 RGB pixels, and
/// with the headers of DDP, UDP, and IP it fits one Ethernet frame.
pub const MAX_DATA_BYTES: usize = 1440;

/// The number of bytes of the header.
pub const HEADER_BYTES: usize = 10;

/// Gives the packets of one frame, in the order of their data.
///
/// `rgb` holds the red, the green, and the blue byte of each pixel. A frame of 0
/// bytes has no pixel to show, so it gives no packet.
#[must_use]
pub fn packets(_rgb: &[u8]) -> Vec<Vec<u8>> {
    vec![Vec::new()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The flags of a packet that is not the last one of its frame.
    const FLAGS: u8 = 0x40;
    /// The flags of the last packet of a frame.
    const FLAGS_WITH_PUSH: u8 = 0x41;
    /// The bytes of a frame of 64x64 RGB pixels.
    const PANEL_BYTES: usize = 64 * 64 * 3;

    /// A frame of `length` bytes. 251 is a prime number, so the bytes of two
    /// parts of the frame are different when the parts change their places.
    fn frame(length: usize) -> Vec<u8> {
        (0..=250).cycle().take(length).collect()
    }

    /// The values that a receiver reads out of one packet.
    #[derive(Debug, PartialEq, Eq)]
    struct Parsed<'a> {
        flags: u8,
        sequence: u8,
        data_type: u8,
        output: u8,
        offset: usize,
        length: usize,
        data: &'a [u8],
    }

    fn parse(packet: &[u8]) -> Parsed<'_> {
        let (header, data) = packet
            .split_first_chunk::<HEADER_BYTES>()
            .expect("a packet starts with its header");
        let &[flags, sequence, data_type, output, o0, o1, o2, o3, l0, l1] = header;
        Parsed {
            flags,
            sequence,
            data_type,
            output,
            offset: usize::try_from(u32::from_be_bytes([o0, o1, o2, o3])).unwrap(),
            length: usize::from(u16::from_be_bytes([l0, l1])),
            data,
        }
    }

    /// Asserts each rule that the packets of a frame obey, and gives the number
    /// of the packets.
    fn assert_carries(rgb: &[u8]) -> usize {
        let packets = packets(rgb);
        let mut next = 0;
        for (index, packet) in packets.iter().enumerate() {
            let parsed = parse(packet);
            let is_last = index + 1 == packets.len();
            let flags = if is_last { FLAGS_WITH_PUSH } else { FLAGS };
            assert_eq!(parsed.flags, flags, "packet {index}");
            assert_eq!(parsed.sequence, 0, "packet {index}");
            assert_eq!(parsed.data_type, 1, "packet {index}");
            assert_eq!(parsed.output, 1, "packet {index}");
            assert_eq!(parsed.offset, next, "packet {index}");
            assert_eq!(parsed.length, parsed.data.len(), "packet {index}");
            assert!(parsed.length <= 1440, "packet {index}");
            assert!(parsed.length > 0, "packet {index}");
            next += parsed.length;
        }
        let data: Vec<u8> = packets
            .iter()
            .flat_map(|packet| parse(packet).data.to_vec())
            .collect();
        assert_eq!(data, rgb);
        packets.len()
    }

    #[test]
    fn a_frame_of_the_panel_takes_9_packets_that_cover_it_one_time() {
        assert_eq!(assert_carries(&frame(PANEL_BYTES)), 9);
    }

    /// The offset 11520 is 0x2D00, and the length 768 is 0x0300.
    #[test]
    fn the_header_of_the_last_packet_of_the_panel_has_these_bytes() {
        let packets = packets(&frame(PANEL_BYTES));
        let last = packets.last().expect("a last packet");
        let header = last.get(..HEADER_BYTES).expect("a header");
        assert_eq!(header, [0x41, 0, 1, 1, 0, 0, 0x2D, 0, 0x03, 0]);
    }

    #[test]
    fn a_frame_of_exactly_one_packet_takes_one_packet_with_the_push_flag() {
        assert_eq!(assert_carries(&frame(1440)), 1);
    }

    #[test]
    fn one_more_byte_takes_a_second_packet() {
        assert_eq!(assert_carries(&frame(1441)), 2);
    }

    #[test]
    fn a_frame_of_0_bytes_takes_no_packet() {
        assert_eq!(assert_carries(&[]), 0);
    }
}
