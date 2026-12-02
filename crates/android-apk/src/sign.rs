//! APK Signature Scheme v2 signing.
//!
//! This is intentionally self-contained: no Java, no `apksigner`, no Android
//! SDK. v2 is sufficient for `minSdkVersion >= 24`.

use std::{
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom, Write},
    path::Path,
};

use anyhow::{Context as _, anyhow, bail, ensure};
use p12_keystore::{KeyStoreEntry, Pkcs12ImportPolicy};
use ring::rand::SystemRandom;
use ring::signature::{self, EcdsaKeyPair, RsaKeyPair, UnparsedPublicKey};

const APK_SIG_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";
const V2_BLOCK_ID: u32 = 0x7109_871a;
const VERITY_PADDING_BLOCK_ID: u32 = 0x4272_6577;
const ANDROID_COMMON_PAGE_ALIGNMENT_BYTES: usize = 4096;
const CHUNK_SIZE: usize = 1024 * 1024;

const ALG_RSA_PKCS1_SHA256: u32 = 0x0103;
const ALG_ECDSA_P256_SHA256: u32 = 0x0201;

/// Controls the layout of the APK signing block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SigningLayout {
    /// v2 only.
    Minimal,
    /// v2 plus the zero-filled verity padding block used by the Android Gradle
    /// Plugin. The v2 signed data also contains the four trailing zero bytes
    /// emitted by `apksigner`/AGP.
    GradleLike,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    RsaPkcs1Sha256,
    EcdsaP256Sha256,
}

impl Algorithm {
    fn id(self) -> u32 {
        match self {
            Self::RsaPkcs1Sha256 => ALG_RSA_PKCS1_SHA256,
            Self::EcdsaP256Sha256 => ALG_ECDSA_P256_SHA256,
        }
    }
}

pub struct SigningKey {
    certificate_chain: Vec<Vec<u8>>,
    private_key_pkcs8: Vec<u8>,
    public_key_spki: Vec<u8>,
    algorithm: Algorithm,
}

impl SigningKey {
    /// Loads a signing key from a JKS or PKCS#12 keystore.
    ///
    /// `key_password` may be `None` when it is the same as `store_password`.
    pub fn from_keystore(
        bytes: &[u8],
        store_password: &str,
        key_password: Option<&str>,
        alias: Option<&str>,
    ) -> anyhow::Result<Self> {
        if bytes.starts_with(&[0xfe, 0xed, 0xfe, 0xed]) {
            Self::from_jks(bytes, store_password, key_password, alias)
        } else {
            Self::from_pkcs12(bytes, store_password, key_password, alias)
        }
    }

    fn from_jks(
        bytes: &[u8],
        store_password: &str,
        key_password: Option<&str>,
        alias: Option<&str>,
    ) -> anyhow::Result<Self> {
        let mut store = jks::KeyStore::new();
        store
            .load(Cursor::new(bytes), store_password.as_bytes())
            .map_err(|error| anyhow!("failed to parse JKS keystore: {error}"))?;

        let aliases = store
            .aliases()
            .into_iter()
            .filter(|alias| store.is_private_key_entry(alias))
            .collect::<Vec<_>>();
        let alias = select_alias(&aliases, alias)?;

        let key_password = key_password.unwrap_or(store_password);
        let entry = store
            .get_private_key_entry(&alias, key_password.as_bytes())
            .map_err(|error| {
                anyhow!("failed to read private key `{alias}` from JKS keystore: {error}")
            })?;

        let certificate_chain = entry
            .certificate_chain
            .into_iter()
            .map(|certificate| certificate.content)
            .collect();
        let algorithm = Algorithm::detect(&entry.private_key)?;
        Self::from_parts(entry.private_key, certificate_chain, algorithm)
    }

    fn from_pkcs12(
        bytes: &[u8],
        store_password: &str,
        key_password: Option<&str>,
        alias: Option<&str>,
    ) -> anyhow::Result<Self> {
        // PKCS#12 normally uses one password for the whole store, but some
        // tools allow a separate key password. Try both before giving up.
        let mut passwords = vec![store_password];
        if let Some(key_password) = key_password
            && key_password != store_password
        {
            passwords.push(key_password);
        }

        let mut last_error = None;
        for password in passwords {
            let store = match p12_keystore::KeyStore::from_pkcs12(
                bytes,
                password,
                Pkcs12ImportPolicy::Strict,
            ) {
                Ok(store) => store,
                Err(error) => {
                    last_error = Some(error);
                    continue;
                }
            };

            let entries = store
                .entries()
                .filter_map(|(alias, entry)| match entry {
                    KeyStoreEntry::PrivateKeyChain(chain) => Some((alias.clone(), chain)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let aliases = entries
                .iter()
                .map(|(alias, _)| alias.clone())
                .collect::<Vec<_>>();
            let alias = select_alias(&aliases, alias)?;
            let (_, chain) = entries
                .into_iter()
                .find(|(candidate, _)| *candidate == alias)
                .expect("selected alias came from the entry list");

            let private_key = chain.key().as_der().to_vec();
            let certificate_chain = chain
                .certs()
                .iter()
                .map(|certificate| certificate.as_der().to_vec())
                .collect();
            let algorithm = Algorithm::detect(&private_key)?;
            return Self::from_parts(private_key, certificate_chain, algorithm);
        }

        match last_error {
            Some(error) => Err(anyhow!("failed to decrypt PKCS#12 keystore: {error}")),
            None => Err(anyhow!("failed to decrypt PKCS#12 keystore")),
        }
    }

    /// Loads a persistent debug key, generating it if it does not exist yet.
    ///
    /// The generated key is an ECDSA P-256 key stored as PKCS#12 with alias
    /// `androiddebugkey` and password `android`.
    pub fn load_or_generate_debug(path: &Path) -> anyhow::Result<Self> {
        if path.exists() {
            let bytes = std::fs::read(path)
                .with_context(|| format!("failed to read debug keystore {}", path.display()))?;
            return Self::from_keystore(
                &bytes,
                "android",
                Some("android"),
                Some("androiddebugkey"),
            );
        }

        let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
        let pfx = generate_keystore(
            &key_pair,
            "Android Debug",
            Some("Android"),
            Some("US"),
            "androiddebugkey",
            "android",
        )?;

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, &pfx)
            .with_context(|| format!("failed to write debug keystore {}", path.display()))?;

        Self::from_pkcs12(&pfx, "android", Some("android"), Some("androiddebugkey"))
    }

    fn from_parts(
        private_key_pkcs8: Vec<u8>,
        certificate_chain: Vec<Vec<u8>>,
        algorithm: Algorithm,
    ) -> anyhow::Result<Self> {
        let public_key_spki = spki_from_certificate(
            certificate_chain
                .first()
                .ok_or_else(|| anyhow!("signing certificate chain is empty"))?,
        )?;
        Ok(Self {
            certificate_chain,
            private_key_pkcs8,
            public_key_spki,
            algorithm,
        })
    }

    fn sign(&self, data: &[u8]) -> anyhow::Result<Vec<u8>> {
        let rng = SystemRandom::new();
        match self.algorithm {
            Algorithm::RsaPkcs1Sha256 => {
                let key = RsaKeyPair::from_pkcs8(&self.private_key_pkcs8)
                    .map_err(|error| anyhow!("unsupported RSA private key: {error:?}"))?;
                let mut signature = vec![0u8; key.public().modulus_len()];
                key.sign(&signature::RSA_PKCS1_SHA256, &rng, data, &mut signature)
                    .map_err(|_| anyhow!("RSA signing failed"))?;
                Ok(signature)
            }
            Algorithm::EcdsaP256Sha256 => {
                let key = EcdsaKeyPair::from_pkcs8(
                    &signature::ECDSA_P256_SHA256_ASN1_SIGNING,
                    &self.private_key_pkcs8,
                    &rng,
                )
                .map_err(|error| anyhow!("unsupported ECDSA P-256 private key: {error:?}"))?;
                Ok(key
                    .sign(&rng, data)
                    .map_err(|_| anyhow!("ECDSA signing failed"))?
                    .as_ref()
                    .to_vec())
            }
        }
    }
}

/// Generates a new RSA PKCS#12 keystore suitable for Android release signing.
///
/// RSA PKCS#1 v1.5 signatures are deterministic, so APKs signed with the
/// resulting key are reproducible. The PKCS#12 file uses the modern
/// PBES2/AES-256 and HMAC-SHA256 defaults, which are readable without OpenSSL's
/// `-legacy` provider.
pub fn generate_pkcs12(
    alias: &str,
    password: &str,
    common_name: &str,
    organization_name: Option<&str>,
    country_name: Option<&str>,
) -> anyhow::Result<Vec<u8>> {
    let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_RSA_SHA256)?;
    generate_keystore(
        &key_pair,
        common_name,
        organization_name,
        country_name,
        alias,
        password,
    )
}

/// Builds a PKCS#12 keystore from a self-signed certificate for `key_pair`.
fn generate_keystore(
    key_pair: &rcgen::KeyPair,
    common_name: &str,
    organization_name: Option<&str>,
    country_name: Option<&str>,
    alias: &str,
    password: &str,
) -> anyhow::Result<Vec<u8>> {
    let mut params = rcgen::CertificateParams::default();
    let mut distinguished_name = rcgen::DistinguishedName::new();
    distinguished_name.push(rcgen::DnType::CommonName, common_name);
    if let Some(organization_name) = organization_name {
        distinguished_name.push(rcgen::DnType::OrganizationName, organization_name);
    }
    if let Some(country_name) = country_name {
        distinguished_name.push(rcgen::DnType::CountryName, country_name);
    }
    params.distinguished_name = distinguished_name;

    let certificate = params.self_signed(key_pair)?;
    write_pkcs12(
        &key_pair.serialize_der(),
        certificate.der(),
        alias,
        password,
    )
}

fn write_pkcs12(
    private_key_der: &[u8],
    certificate_der: &[u8],
    alias: &str,
    password: &str,
) -> anyhow::Result<Vec<u8>> {
    let mut store = p12_keystore::KeyStore::new();
    store.add_entry(
        alias,
        p12_keystore::KeyStoreEntry::PrivateKeyChain(p12_keystore::PrivateKeyChain::new(
            alias,
            p12_keystore::PrivateKey::from_der(private_key_der)?,
            [p12_keystore::Certificate::from_der(certificate_der)?],
        )),
    );
    Ok(store.writer(password).write()?)
}

impl Algorithm {
    fn detect(private_key_pkcs8: &[u8]) -> anyhow::Result<Self> {
        if RsaKeyPair::from_pkcs8(private_key_pkcs8).is_ok() {
            return Ok(Self::RsaPkcs1Sha256);
        }
        let rng = SystemRandom::new();
        if EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            private_key_pkcs8,
            &rng,
        )
        .is_ok()
        {
            return Ok(Self::EcdsaP256Sha256);
        }
        bail!("unsupported private key: expected RSA (PKCS#8) or ECDSA P-256")
    }
}

/// Signs an already-packed ZIP/APK using APK Signature Scheme v2.
pub fn sign_v2(apk: Vec<u8>, key: &SigningKey) -> anyhow::Result<Vec<u8>> {
    sign_v2_with_layout(apk, key, SigningLayout::Minimal)
}

/// Signs an already-packed ZIP/APK using APK Signature Scheme v2 with a
/// specific signing-block layout.
pub fn sign_v2_with_layout(
    apk: Vec<u8>,
    key: &SigningKey,
    layout: SigningLayout,
) -> anyhow::Result<Vec<u8>> {
    let (cd_offset, cd_size, eocd_offset) = eocd_info(&apk)?;
    let digest = digest_sections(
        &apk[..cd_offset],
        &apk[cd_offset..cd_offset + cd_size],
        &apk[eocd_offset..],
        cd_offset as u32,
    );
    let signed_data = signed_data(key.algorithm, &digest, &key.certificate_chain, layout);
    let signature = key.sign(&signed_data)?;
    let v2 = v2_block(
        key.algorithm,
        &signed_data,
        &signature,
        &key.public_key_spki,
    );
    let block = signing_block(&v2, layout);
    insert_signing_block(apk, cd_offset, eocd_offset, block)
}

/// Signs an APK in place by inserting the signing block in front of its central
/// directory. The unsigned APK can therefore be written straight to the final
/// output file.
pub fn sign_v2_in_place(
    file: &mut File,
    key: &SigningKey,
    layout: SigningLayout,
) -> anyhow::Result<()> {
    let (cd_offset, cd_size, eocd_offset, file_len) = eocd_info_seek(file)?;
    let digest = digest_sections_seek(file, cd_offset, cd_size, eocd_offset, file_len)?;
    let signed_data = signed_data(key.algorithm, &digest, &key.certificate_chain, layout);
    let signature = key.sign(&signed_data)?;
    let v2 = v2_block(
        key.algorithm,
        &signed_data,
        &signature,
        &key.public_key_spki,
    );
    let block = signing_block(&v2, layout);

    // The central directory and the EOCD move to the right by the size of the
    // signing block. They are small compared to the archive contents, so they
    // are loaded in memory and rewritten after the block.
    let tail_len = file_len - cd_offset;
    file.seek(SeekFrom::Start(cd_offset as u64))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)?;

    let eocd_in_tail = eocd_offset - cd_offset;
    let new_cd_offset = u32::try_from(cd_offset + block.len())
        .map_err(|_| anyhow!("APK is too large after signing"))?;
    tail[eocd_in_tail + 16..eocd_in_tail + 20].copy_from_slice(&new_cd_offset.to_le_bytes());

    file.seek(SeekFrom::Start(cd_offset as u64))?;
    file.write_all(&block)?;
    file.write_all(&tail)?;
    file.set_len((cd_offset + block.len() + tail_len) as u64)?;
    file.flush()?;
    Ok(())
}

/// Verifies the v2 signature of an APK. Intended for tests and diagnostics.
pub fn verify_v2(apk: &[u8]) -> anyhow::Result<()> {
    let (cd_offset, cd_size, eocd_offset) = eocd_info(apk)?;
    ensure!(
        cd_offset >= 24 && &apk[cd_offset - 16..cd_offset] == APK_SIG_BLOCK_MAGIC,
        "APK signing block magic not found"
    );
    let block_size =
        u64::from_le_bytes(apk[cd_offset - 24..cd_offset - 16].try_into().unwrap()) as usize;
    let block_start = cd_offset
        .checked_sub(block_size + 8)
        .ok_or_else(|| anyhow!("invalid APK signing block size"))?;
    ensure!(
        u64::from_le_bytes(apk[block_start..block_start + 8].try_into().unwrap()) as usize
            == block_size,
        "APK signing block size mismatch"
    );

    let mut pairs = &apk[block_start + 8..cd_offset - 24];
    let mut v2 = None;
    while !pairs.is_empty() {
        ensure!(pairs.len() >= 8, "truncated APK signing block");
        let pair_len = u64::from_le_bytes(pairs[..8].try_into().unwrap()) as usize;
        ensure!(
            pairs.len() >= 8 + pair_len,
            "truncated APK signing block pair"
        );
        ensure!(pair_len >= 4, "invalid APK signing block pair");
        let id = u32::from_le_bytes(pairs[8..12].try_into().unwrap());
        if id == V2_BLOCK_ID {
            v2 = Some(&pairs[12..8 + pair_len]);
        }
        pairs = &pairs[8 + pair_len..];
    }
    let v2 = v2.ok_or_else(|| anyhow!("APK v2 signature block not found"))?;

    let (signers, rest) = read_length_prefixed(v2)?;
    ensure!(rest.is_empty(), "trailing data in v2 block");
    let (signer, rest) = read_length_prefixed(signers)?;
    ensure!(rest.is_empty(), "trailing data in v2 signers");
    let (signed_data, rest) = read_length_prefixed(signer)?;
    let (signatures, rest) = read_length_prefixed(rest)?;
    let (public_key, rest) = read_length_prefixed(rest)?;
    ensure!(rest.is_empty(), "trailing data in v2 signer");

    let (digests, rest) = read_length_prefixed(signed_data)?;
    let (certificates, rest) = read_length_prefixed(rest)?;
    let (_attributes, rest) = read_length_prefixed(rest)?;
    ensure!(
        rest.iter().all(|byte| *byte == 0),
        "trailing data in v2 signed data"
    );

    ensure!(digests.len() >= 4, "truncated v2 digest");
    let (digest_entry, rest) = read_length_prefixed(digests)?;
    ensure!(rest.is_empty(), "trailing data in v2 digests");
    ensure!(digest_entry.len() >= 4, "truncated v2 digest entry");
    let algorithm = u32::from_le_bytes(digest_entry[..4].try_into().unwrap());
    let (expected_digest, rest) = read_length_prefixed(&digest_entry[4..])?;
    ensure!(rest.is_empty(), "trailing data in v2 digest entry");

    let computed = digest_sections(
        &apk[..block_start],
        &apk[cd_offset..cd_offset + cd_size],
        &apk[eocd_offset..],
        block_start as u32,
    );
    ensure!(
        computed.as_slice() == expected_digest,
        "v2 content digest mismatch"
    );

    ensure!(signatures.len() >= 4, "truncated v2 signature");
    let (signature_entry, rest) = read_length_prefixed(signatures)?;
    ensure!(rest.is_empty(), "trailing data in v2 signatures");
    ensure!(signature_entry.len() >= 4, "truncated v2 signature entry");
    let signature_algorithm = u32::from_le_bytes(signature_entry[..4].try_into().unwrap());
    let (signature, rest) = read_length_prefixed(&signature_entry[4..])?;
    ensure!(rest.is_empty(), "trailing data in v2 signature entry");
    ensure!(
        signature_algorithm == algorithm,
        "v2 signature algorithm mismatch"
    );

    let (leaf, _) = read_length_prefixed(certificates)?;
    let (_, certificate) = x509_parser::parse_x509_certificate(leaf)
        .map_err(|error| anyhow!("failed to parse signing certificate: {error:?}"))?;
    let spki = &certificate.tbs_certificate.subject_pki;
    ensure!(public_key == spki.raw, "v2 public key mismatch");

    match algorithm {
        ALG_RSA_PKCS1_SHA256 => UnparsedPublicKey::new(
            &signature::RSA_PKCS1_2048_8192_SHA256,
            spki.subject_public_key.data.as_ref(),
        )
        .verify(signed_data, signature)
        .map_err(|_| anyhow!("RSA signature verification failed"))?,
        ALG_ECDSA_P256_SHA256 => UnparsedPublicKey::new(
            &signature::ECDSA_P256_SHA256_ASN1,
            spki.subject_public_key.data.as_ref(),
        )
        .verify(signed_data, signature)
        .map_err(|_| anyhow!("ECDSA signature verification failed"))?,
        _ => bail!("unsupported v2 signature algorithm {algorithm:#x}"),
    }

    Ok(())
}

fn eocd_info(apk: &[u8]) -> anyhow::Result<(usize, usize, usize)> {
    let mut offset = apk
        .len()
        .checked_sub(22)
        .ok_or_else(|| anyhow!("APK is too small"))?;
    loop {
        if &apk[offset..offset + 4] == b"PK\x05\x06" {
            let comment_len =
                u16::from_le_bytes(apk[offset + 20..offset + 22].try_into().unwrap()) as usize;
            if offset + 22 + comment_len == apk.len() {
                let cd_size =
                    u32::from_le_bytes(apk[offset + 12..offset + 16].try_into().unwrap()) as usize;
                let cd_offset =
                    u32::from_le_bytes(apk[offset + 16..offset + 20].try_into().unwrap()) as usize;
                ensure!(
                    cd_offset + cd_size <= apk.len(),
                    "invalid ZIP central directory bounds"
                );
                return Ok((cd_offset, cd_size, offset));
            }
        }
        if offset == 0 {
            break;
        }
        offset -= 1;
    }
    bail!("ZIP end-of-central-directory record not found")
}

fn eocd_info_seek<R: Read + Seek>(input: &mut R) -> anyhow::Result<(usize, usize, usize, usize)> {
    let file_len =
        usize::try_from(input.seek(SeekFrom::End(0))?).map_err(|_| anyhow!("APK is too large"))?;
    ensure!(file_len >= 22, "APK is too small");

    // The EOCD is located within the last 22 bytes plus the (at most 64 KiB)
    // archive comment.
    let tail_len = file_len.min(22 + u16::MAX as usize);
    let tail_start = file_len - tail_len;
    input.seek(SeekFrom::Start(tail_start as u64))?;
    let mut tail = vec![0u8; tail_len];
    input.read_exact(&mut tail)?;

    let mut offset = tail_len - 22;
    loop {
        if &tail[offset..offset + 4] == b"PK\x05\x06" {
            let comment_len =
                u16::from_le_bytes(tail[offset + 20..offset + 22].try_into().unwrap()) as usize;
            if tail_start + offset + 22 + comment_len == file_len {
                let cd_size =
                    u32::from_le_bytes(tail[offset + 12..offset + 16].try_into().unwrap()) as usize;
                let cd_offset =
                    u32::from_le_bytes(tail[offset + 16..offset + 20].try_into().unwrap()) as usize;
                ensure!(
                    cd_offset + cd_size <= file_len,
                    "invalid ZIP central directory bounds"
                );
                return Ok((cd_offset, cd_size, tail_start + offset, file_len));
            }
        }
        if offset == 0 {
            break;
        }
        offset -= 1;
    }
    bail!("ZIP end-of-central-directory record not found")
}

fn digest_sections(
    entries: &[u8],
    central_directory: &[u8],
    eocd: &[u8],
    cd_offset: u32,
) -> [u8; 32] {
    let mut eocd = eocd.to_vec();
    eocd[16..20].copy_from_slice(&cd_offset.to_le_bytes());

    let mut chunk_digests = Vec::new();
    digest_section(&mut chunk_digests, entries);
    digest_section(&mut chunk_digests, central_directory);
    digest_section(&mut chunk_digests, &eocd);

    top_level_digest(chunk_digests)
}

/// Computes the v2 content digest from a seekable unsigned APK.
fn digest_sections_seek<R: Read + Seek>(
    input: &mut R,
    cd_offset: usize,
    cd_size: usize,
    eocd_offset: usize,
    file_len: usize,
) -> anyhow::Result<[u8; 32]> {
    let mut chunk_digests = Vec::new();
    input.seek(SeekFrom::Start(0))?;
    digest_section_reader(&mut chunk_digests, input, cd_offset as u64)?;
    digest_section_reader(&mut chunk_digests, input, cd_size as u64)?;

    let mut eocd = vec![0u8; file_len - eocd_offset];
    input.read_exact(&mut eocd)?;
    eocd[16..20].copy_from_slice(&(cd_offset as u32).to_le_bytes());
    digest_section(&mut chunk_digests, &eocd);

    Ok(top_level_digest(chunk_digests))
}

fn top_level_digest(chunk_digests: Vec<u8>) -> [u8; 32] {
    let mut top_level = Vec::with_capacity(5 + chunk_digests.len());
    top_level.push(0x5a);
    top_level.extend_from_slice(&((chunk_digests.len() / 32) as u32).to_le_bytes());
    top_level.extend_from_slice(&chunk_digests);
    ring::digest::digest(&ring::digest::SHA256, &top_level)
        .as_ref()
        .try_into()
        .expect("SHA-256 digest is 32 bytes")
}

fn digest_section(out: &mut Vec<u8>, data: &[u8]) {
    for chunk in data.chunks(CHUNK_SIZE) {
        let mut context = ring::digest::Context::new(&ring::digest::SHA256);
        context.update(&[0xa5]);
        context.update(&(chunk.len() as u32).to_le_bytes());
        context.update(chunk);
        out.extend_from_slice(context.finish().as_ref());
    }
}

fn digest_section_reader<R: Read>(
    out: &mut Vec<u8>,
    reader: &mut R,
    mut len: u64,
) -> std::io::Result<()> {
    let mut buffer = vec![0u8; CHUNK_SIZE];
    while len > 0 {
        let chunk_len = len.min(CHUNK_SIZE as u64) as usize;
        reader.read_exact(&mut buffer[..chunk_len])?;

        let mut context = ring::digest::Context::new(&ring::digest::SHA256);
        context.update(&[0xa5]);
        context.update(&(chunk_len as u32).to_le_bytes());
        context.update(&buffer[..chunk_len]);
        out.extend_from_slice(context.finish().as_ref());

        len -= chunk_len as u64;
    }
    Ok(())
}

fn signed_data(
    algorithm: Algorithm,
    digest: &[u8],
    certificates: &[Vec<u8>],
    layout: SigningLayout,
) -> Vec<u8> {
    let mut digest_entry = Vec::new();
    digest_entry.extend_from_slice(&algorithm.id().to_le_bytes());
    digest_entry.extend_from_slice(&length_prefixed(digest));
    let digests_content = length_prefixed(&digest_entry);

    let mut certificates_content = Vec::new();
    for certificate in certificates {
        certificates_content.extend_from_slice(&length_prefixed(certificate));
    }

    let mut out = Vec::new();
    out.extend_from_slice(&length_prefixed(&digests_content));
    out.extend_from_slice(&length_prefixed(&certificates_content));
    out.extend_from_slice(&length_prefixed(&[]));
    if layout == SigningLayout::GradleLike {
        // AGP's signer leaves an empty 4-byte field after the attribute
        // sequence.
        out.extend_from_slice(&[0, 0, 0, 0]);
    }
    out
}

fn v2_block(
    algorithm: Algorithm,
    signed_data: &[u8],
    signature: &[u8],
    public_key: &[u8],
) -> Vec<u8> {
    let mut signature_entry = Vec::new();
    signature_entry.extend_from_slice(&algorithm.id().to_le_bytes());
    signature_entry.extend_from_slice(&length_prefixed(signature));
    let signatures_content = length_prefixed(&signature_entry);

    let mut signer = Vec::new();
    signer.extend_from_slice(&length_prefixed(signed_data));
    signer.extend_from_slice(&length_prefixed(&signatures_content));
    signer.extend_from_slice(&length_prefixed(public_key));
    let signers_content = length_prefixed(&signer);
    length_prefixed(&signers_content)
}

fn signing_block(v2: &[u8], layout: SigningLayout) -> Vec<u8> {
    let mut pairs = Vec::new();
    pairs.extend_from_slice(&(4 + v2.len() as u64).to_le_bytes());
    pairs.extend_from_slice(&V2_BLOCK_ID.to_le_bytes());
    pairs.extend_from_slice(v2);

    if layout == SigningLayout::GradleLike {
        let base_size = 8 + pairs.len() + 8 + 16;
        let remainder = base_size % ANDROID_COMMON_PAGE_ALIGNMENT_BYTES;
        if remainder != 0 {
            let mut padding = ANDROID_COMMON_PAGE_ALIGNMENT_BYTES - remainder;
            if padding < 12 {
                padding += ANDROID_COMMON_PAGE_ALIGNMENT_BYTES;
            }
            // The padding counts as a full ID-value pair: an 8-byte length
            // field, a 4-byte ID, and zero-filled value bytes.
            let pair_len = padding - 8;
            pairs.extend_from_slice(&(pair_len as u64).to_le_bytes());
            pairs.extend_from_slice(&VERITY_PADDING_BLOCK_ID.to_le_bytes());
            pairs.resize(pairs.len() + padding - 12, 0);
        }
    }

    let block_size = pairs.len() as u64 + 8 + 16;
    let mut out = Vec::with_capacity(block_size as usize + 8);
    out.extend_from_slice(&block_size.to_le_bytes());
    out.extend_from_slice(&pairs);
    out.extend_from_slice(&block_size.to_le_bytes());
    out.extend_from_slice(APK_SIG_BLOCK_MAGIC);
    out
}

fn insert_signing_block(
    apk: Vec<u8>,
    cd_offset: usize,
    eocd_offset: usize,
    block: Vec<u8>,
) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(apk.len() + block.len());
    out.extend_from_slice(&apk[..cd_offset]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&apk[cd_offset..]);

    let new_eocd_offset = eocd_offset + block.len();
    let new_cd_offset = cd_offset + block.len();
    ensure!(
        new_eocd_offset + 20 <= out.len(),
        "invalid EOCD offset after signing"
    );
    out[new_eocd_offset + 16..new_eocd_offset + 20]
        .copy_from_slice(&(new_cd_offset as u32).to_le_bytes());
    Ok(out)
}

fn length_prefixed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

fn read_length_prefixed(data: &[u8]) -> anyhow::Result<(&[u8], &[u8])> {
    ensure!(data.len() >= 4, "truncated length-prefixed value");
    let len = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    ensure!(
        data.len() >= 4 + len,
        "length-prefixed value exceeds buffer"
    );
    Ok((&data[4..4 + len], &data[4 + len..]))
}

fn select_alias(aliases: &[String], wanted: Option<&str>) -> anyhow::Result<String> {
    match wanted {
        Some(wanted) => aliases
            .iter()
            .find(|alias| alias.eq_ignore_ascii_case(wanted))
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "no private key with alias `{wanted}` in keystore; available aliases: {aliases:?}"
                )
            }),
        None => aliases
            .first()
            .cloned()
            .ok_or_else(|| anyhow!("keystore contains no private key")),
    }
}

fn spki_from_certificate(certificate: &[u8]) -> anyhow::Result<Vec<u8>> {
    let (_, certificate) = x509_parser::parse_x509_certificate(certificate)
        .map_err(|error| anyhow!("failed to parse signing certificate: {error:?}"))?;
    Ok(certificate.tbs_certificate.subject_pki.raw.to_vec())
}
