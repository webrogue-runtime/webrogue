//! Shared `ResStringPool` writer used by AXML and resources.arsc.

pub const RES_STRING_POOL_TYPE: u16 = 0x0001;

pub fn write(strings: &[String]) -> Vec<u8> {
    const HEADER_SIZE: usize = 28;
    let strings_start = HEADER_SIZE + 4 * strings.len();
    let mut data = Vec::new();
    let mut offsets = Vec::with_capacity(strings.len());
    for value in strings {
        offsets.push(data.len() as u32);
        write_len(&mut data, value.encode_utf16().count());
        write_len(&mut data, value.len());
        data.extend_from_slice(value.as_bytes());
        data.push(0);
    }
    while !(strings_start + data.len()).is_multiple_of(4) {
        data.push(0);
    }
    let size = strings_start + data.len();

    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&RES_STRING_POOL_TYPE.to_le_bytes());
    out.extend_from_slice(&(HEADER_SIZE as u16).to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // styleCount
    out.extend_from_slice(&0x0000_0100u32.to_le_bytes()); // UTF-8
    out.extend_from_slice(&(strings_start as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
    for offset in offsets {
        out.extend_from_slice(&offset.to_le_bytes());
    }
    out.extend_from_slice(&data);
    out
}

fn write_len(out: &mut Vec<u8>, len: usize) {
    if len > 0x7f {
        out.push(((len >> 8) as u8) | 0x80);
        out.push((len & 0xff) as u8);
    } else {
        out.push(len as u8);
    }
}

/// Writes a UTF-16 `ResStringPool`, as aapt2 uses for the manifest.
pub fn write_utf16(strings: &[String]) -> Vec<u8> {
    const HEADER_SIZE: usize = 28;
    let strings_start = HEADER_SIZE + 4 * strings.len();
    let mut data = Vec::new();
    let mut offsets = Vec::with_capacity(strings.len());
    for value in strings {
        offsets.push(data.len() as u32);
        let units = value.encode_utf16().collect::<Vec<_>>();
        write_utf16_len(&mut data, units.len());
        for unit in units {
            data.extend_from_slice(&unit.to_le_bytes());
        }
        data.extend_from_slice(&0u16.to_le_bytes());
    }
    while !(strings_start + data.len()).is_multiple_of(4) {
        data.push(0);
    }
    let size = strings_start + data.len();

    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&RES_STRING_POOL_TYPE.to_le_bytes());
    out.extend_from_slice(&(HEADER_SIZE as u16).to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // styleCount
    out.extend_from_slice(&0u32.to_le_bytes()); // UTF-16
    out.extend_from_slice(&(strings_start as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
    for offset in offsets {
        out.extend_from_slice(&offset.to_le_bytes());
    }
    out.extend_from_slice(&data);
    out
}

fn write_utf16_len(out: &mut Vec<u8>, len: usize) {
    if len > 0x7fff {
        out.extend_from_slice(&(((len >> 16) as u16) | 0x8000).to_le_bytes());
        out.extend_from_slice(&((len & 0xffff) as u16).to_le_bytes());
    } else {
        out.extend_from_slice(&(len as u16).to_le_bytes());
    }
}
