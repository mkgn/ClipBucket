use clipbucket_platform::RawClip;

/// Computes the canonical BLAKE3 hex hash for deduplication:
/// - `text/plain` when present (so plain & rich copies of the same text deduplicate)
/// - `image/png` when present
/// - `text/uri-list` when present
/// - otherwise sorted `(mime_type, bytes)` representations.
pub fn canonical_hash(clip: &RawClip) -> String {
    let mut hasher = blake3::Hasher::new();

    if let Some(text) = clip.find_mime("text/plain") {
        hasher.update(b"text/plain\0");
        hasher.update(text);
    } else if let Some(png) = clip.find_mime("image/png") {
        hasher.update(b"image/png\0");
        hasher.update(png);
    } else if let Some(uris) = clip.find_mime("text/uri-list") {
        hasher.update(b"text/uri-list\0");
        hasher.update(uris);
    } else {
        let mut reps: Vec<(&str, &[u8])> = clip
            .representations
            .iter()
            .map(|r| (r.mime_type.as_str(), r.bytes.as_slice()))
            .collect();
        reps.sort_by_key(|(mime, _)| *mime);
        for (mime, bytes) in reps {
            hasher.update(mime.as_bytes());
            hasher.update(b"\0");
            hasher.update(bytes);
            hasher.update(b"\0");
        }
    }

    hasher.finalize().to_hex().to_string()
}
