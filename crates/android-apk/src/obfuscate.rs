//! Reproduces aapt2's `--shorten-resource-paths` renaming.
//!
//! `aapt2 optimize --shorten-resource-paths` renames every resource file to a
//! short name derived from `std::hash<android::StringPiece>`. On 64-bit
//! platforms `android::StringPiece` is `std::string_view`, so libc++ hashes it
//! with CityHash64. The low bits of that hash are encoded as modified base64.
//!
//! The hash is taken over the path *after* aapt2 has auto-versioned resource
//! directories, which is why `res/mipmap-hdpi/...` is hashed as
//! `res/mipmap-hdpi-v4/...` and `res/drawable-night/...` as
//! `res/drawable-night-v8/...`.

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const K0: u64 = 0xc3a5_c85c_97cb_3127;
const K1: u64 = 0xb492_b66f_be98_f273;
const K2: u64 = 0x9ae1_6a3b_2f90_404f;
const K3: u64 = 0xc949_d7c7_509e_6557;

#[inline]
fn load_u64(bytes: &[u8], offset: usize) -> u64 {
    let mut word = [0u8; 8];
    word.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(word)
}

#[inline]
fn load_u32(bytes: &[u8], offset: usize) -> u32 {
    let mut word = [0u8; 4];
    word.copy_from_slice(&bytes[offset..offset + 4]);
    u32::from_le_bytes(word)
}

#[inline]
fn rotate(value: u64, shift: u32) -> u64 {
    if shift == 0 {
        value
    } else {
        value.rotate_right(shift)
    }
}

#[inline]
fn rotate_by_at_least_1(value: u64, shift: u32) -> u64 {
    value.rotate_right(shift)
}

#[inline]
fn shift_mix(value: u64) -> u64 {
    value ^ (value >> 47)
}

#[inline]
fn hash_len_16(u: u64, v: u64) -> u64 {
    const MUL: u64 = 0x9ddf_ea08_eb38_2d69;
    let mut a = (u ^ v).wrapping_mul(MUL);
    a ^= a >> 47;
    let mut b = (v ^ a).wrapping_mul(MUL);
    b ^= b >> 47;
    b.wrapping_mul(MUL)
}

fn hash_len_0_to_16(s: &[u8]) -> u64 {
    let len = s.len() as u64;
    if len > 8 {
        let a = load_u64(s, 0);
        let b = load_u64(s, s.len() - 8);
        return hash_len_16(a, rotate_by_at_least_1(b.wrapping_add(len), len as u32)) ^ b;
    }
    if len >= 4 {
        let a = load_u32(s, 0) as u64;
        let b = load_u32(s, s.len() - 4) as u64;
        return hash_len_16(len + (a << 3), b);
    }
    if len > 0 {
        let a = s[0] as u64;
        let b = s[s.len() >> 1] as u64;
        let c = s[s.len() - 1] as u64;
        let y = a + (b << 8);
        let z = len + (c << 2);
        return shift_mix(y.wrapping_mul(K2) ^ z.wrapping_mul(K3)).wrapping_mul(K2);
    }
    K2
}

fn hash_len_17_to_32(s: &[u8]) -> u64 {
    let len = s.len() as u64;
    let a = load_u64(s, 0).wrapping_mul(K1);
    let b = load_u64(s, 8);
    let c = load_u64(s, s.len() - 8).wrapping_mul(K2);
    let d = load_u64(s, s.len() - 16).wrapping_mul(K0);
    hash_len_16(
        rotate(a.wrapping_sub(b), 43)
            .wrapping_add(rotate(c, 30))
            .wrapping_add(d),
        a.wrapping_add(rotate(b ^ K3, 20))
            .wrapping_sub(c)
            .wrapping_add(len),
    )
}

#[allow(clippy::too_many_arguments)]
fn weak_hash_len_32_with_seeds(
    w: u64,
    x: u64,
    y: u64,
    z: u64,
    mut a: u64,
    mut b: u64,
) -> (u64, u64) {
    a = a.wrapping_add(w);
    b = rotate(b.wrapping_add(a).wrapping_add(z), 21);
    let c = a;
    a = a.wrapping_add(x);
    a = a.wrapping_add(y);
    b = b.wrapping_add(rotate(a, 44));
    (a.wrapping_add(z), b.wrapping_add(c))
}

fn weak_hash_len_32_with_seeds_at(s: &[u8], offset: usize, a: u64, b: u64) -> (u64, u64) {
    weak_hash_len_32_with_seeds(
        load_u64(s, offset),
        load_u64(s, offset + 8),
        load_u64(s, offset + 16),
        load_u64(s, offset + 24),
        a,
        b,
    )
}

fn hash_len_33_to_64(s: &[u8]) -> u64 {
    let len = s.len() as u64;
    let mut z = load_u64(s, 24);
    let mut a =
        load_u64(s, 0).wrapping_add(len.wrapping_add(load_u64(s, s.len() - 16)).wrapping_mul(K0));
    let mut b = rotate(a.wrapping_add(z), 52);
    let mut c = rotate(a, 37);
    a = a.wrapping_add(load_u64(s, 8));
    c = c.wrapping_add(rotate(a, 7));
    a = a.wrapping_add(load_u64(s, 16));
    let vf = a.wrapping_add(z);
    let vs = b.wrapping_add(rotate(a, 31)).wrapping_add(c);
    a = load_u64(s, 16).wrapping_add(load_u64(s, s.len() - 32));
    z = z.wrapping_add(load_u64(s, s.len() - 8));
    b = rotate(a.wrapping_add(z), 52);
    c = rotate(a, 37);
    a = a.wrapping_add(load_u64(s, s.len() - 24));
    c = c.wrapping_add(rotate(a, 7));
    a = a.wrapping_add(load_u64(s, s.len() - 16));
    let wf = a.wrapping_add(z);
    let ws = b.wrapping_add(rotate(a, 31)).wrapping_add(c);
    let r = shift_mix(
        vf.wrapping_add(ws)
            .wrapping_mul(K2)
            .wrapping_add(wf.wrapping_add(vs).wrapping_mul(K0)),
    );
    shift_mix(r.wrapping_mul(K0).wrapping_add(vs)).wrapping_mul(K2)
}

/// CityHash64 as implemented by libc++ for `std::hash<std::string_view>`.
pub fn city_hash_64(data: &[u8]) -> u64 {
    let len = data.len();
    if len <= 32 {
        if len <= 16 {
            hash_len_0_to_16(data)
        } else {
            hash_len_17_to_32(data)
        }
    } else if len <= 64 {
        hash_len_33_to_64(data)
    } else {
        let mut x = load_u64(data, len - 40);
        let mut y = load_u64(data, len - 16).wrapping_add(load_u64(data, len - 56));
        let mut z = hash_len_16(
            load_u64(data, len - 48).wrapping_add(len as u64),
            load_u64(data, len - 24),
        );
        let mut v = weak_hash_len_32_with_seeds_at(data, len - 64, len as u64, z);
        let mut w = weak_hash_len_32_with_seeds_at(data, len - 32, y.wrapping_add(K1), x);
        x = x.wrapping_mul(K1).wrapping_add(load_u64(data, 0));

        let mut remaining = (len - 1) & !63usize;
        let mut offset = 0usize;
        loop {
            x = rotate(
                x.wrapping_add(y)
                    .wrapping_add(v.0)
                    .wrapping_add(load_u64(data, offset + 8)),
                37,
            )
            .wrapping_mul(K1);
            y = rotate(
                y.wrapping_add(v.1)
                    .wrapping_add(load_u64(data, offset + 48)),
                42,
            )
            .wrapping_mul(K1);
            x ^= w.1;
            y = y
                .wrapping_add(v.0)
                .wrapping_add(load_u64(data, offset + 40));
            z = rotate(z.wrapping_add(w.0), 33).wrapping_mul(K1);
            v = weak_hash_len_32_with_seeds_at(
                data,
                offset,
                v.1.wrapping_mul(K1),
                x.wrapping_add(w.0),
            );
            w = weak_hash_len_32_with_seeds_at(
                data,
                offset + 32,
                z.wrapping_add(w.1),
                y.wrapping_add(load_u64(data, offset + 16)),
            );
            std::mem::swap(&mut z, &mut x);
            offset += 64;
            remaining -= 64;
            if remaining == 0 {
                break;
            }
        }
        hash_len_16(
            hash_len_16(v.0, w.0)
                .wrapping_add(shift_mix(y).wrapping_mul(K1))
                .wrapping_add(z),
            hash_len_16(v.1, w.1).wrapping_add(x),
        )
    }
}

/// Encodes the low bits of a path hash as aapt2's modified base64.
fn shortened_name(path: &str, chars: usize) -> String {
    let mut hash = city_hash_64(path.as_bytes());
    let mut name = String::with_capacity(chars);
    for _ in 0..chars {
        name.push(BASE64[(hash & 0x3f) as usize] as char);
        hash >>= 6;
    }
    name
}

/// Returns the resource directory with the version qualifier aapt2 adds before
/// shortening paths.
fn auto_versioned_path(path: &str) -> String {
    let Some(rest) = path.strip_prefix("res/") else {
        return path.to_owned();
    };
    let Some((directory, file_name)) = rest.split_once('/') else {
        return path.to_owned();
    };

    // Already has a version qualifier.
    let has_version = directory.split('-').skip(1).any(|part| {
        part.strip_prefix('v')
            .is_some_and(|v| v.parse::<u32>().is_ok())
    });
    if has_version {
        return path.to_owned();
    }

    let minimum_version = if directory.split('-').any(|part| part == "night") {
        8
    } else if directory.split('-').skip(1).any(|part| {
        matches!(
            part,
            "ldpi" | "mdpi" | "tvdpi" | "hdpi" | "xhdpi" | "xxhdpi" | "xxxhdpi"
        )
    }) {
        4
    } else {
        0
    };

    if minimum_version == 0 {
        path.to_owned()
    } else {
        format!("res/{directory}-v{minimum_version}/{file_name}")
    }
}

/// Returns the path aapt2 would use after `--shorten-resource-paths`.
///
/// `count` is the total number of resources, which selects the hash length.
pub fn shorten_resource_path(path: &str, count: usize) -> String {
    let chars = if count > 4000 { 3 } else { 2 };
    let versioned = auto_versioned_path(path);
    let Some((_, file_name)) = versioned
        .strip_prefix("res/")
        .and_then(|rest| rest.split_once('/'))
    else {
        return path.to_owned();
    };
    let extension = match file_name.rsplit_once('.') {
        Some((_, extension)) => format!(".{extension}"),
        None => String::new(),
    };
    format!("res/{}{extension}", shortened_name(&versioned, chars))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_hash_matches_libcxx() {
        assert_eq!(city_hash_64(&[b'a'; 64]), 0x50d2_b3ae_5db6_09eb);
        assert_eq!(city_hash_64(&[b'a'; 65]), 0xa93f_ddd9_ea72_8f69);
        assert_eq!(city_hash_64(&[b'a'; 100]), 0xf93c_6eb7_9aef_3e30);
    }

    #[test]
    fn matches_aapt2_shortened_names() {
        let cases = [
            ("res/drawable/ic_launcher_background.webp", "res/A4.webp"),
            ("res/drawable/ic_launcher_foreground.webp", "res/n0.webp"),
            (
                "res/drawable-night/ic_launcher_background.webp",
                "res/G4.webp",
            ),
            (
                "res/drawable-night/ic_launcher_foreground.webp",
                "res/Fn.webp",
            ),
            ("res/mipmap-anydpi-v26/ic_launcher.xml", "res/BW.xml"),
            ("res/mipmap-hdpi/ic_launcher.webp", "res/MO.webp"),
            ("res/mipmap-mdpi/ic_launcher.webp", "res/d2.webp"),
            ("res/mipmap-xhdpi/ic_launcher.webp", "res/qs.webp"),
            ("res/mipmap-xxhdpi/ic_launcher.webp", "res/Sn.webp"),
            ("res/mipmap-xxxhdpi/ic_launcher.webp", "res/sK.webp"),
        ];
        for (path, expected) in cases {
            assert_eq!(shorten_resource_path(path, 10), expected, "{path}");
        }
    }
}
