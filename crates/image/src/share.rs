//! An image of this engine, laid out as a registry serves it, so another runtime on the machine (the Kubernetes
//! cluster's containerd) can pull it: packed layers and the config under `dir/sha256/<hex>`, plus the manifest.
use crate::{
    error::{err, Result},
    pack::pack,
    push::{config_json, manifest_json},
    reference::Reference,
    store::Store,
};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub struct Shared {
    pub manifest: Vec<u8>,
    /// `sha256:<hex>` of the manifest.
    pub digest: String,
}

/// Is this an image made here (built, committed, imported), as opposed to one pulled from a registry?
pub fn is_local(store: &Store, r: &Reference) -> bool {
    crate::info::inspect(store, r).is_ok_and(|v| v["RepoDigests"].as_array().is_some_and(Vec::is_empty))
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Write beside and rename: a reader never sees half a file.
fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let part = path.with_extension(format!("part{}", std::process::id()));
    fs::write(&part, bytes)?;
    fs::rename(&part, path)?;
    Ok(())
}

/// Lay out `r` under `dir`. A layer is compressed once and remembered, so the next image that shares it (or the next
/// build that reuses it) costs nothing.
pub fn export(store: &Store, r: &Reference, dir: &Path) -> Result<Shared> {
    let meta = store.get(r)?.ok_or_else(|| err(format!("no such image: {}", r.display())))?;
    let (blobs, notes) = (dir.join("sha256"), dir.join("layers"));
    fs::create_dir_all(&blobs)?;
    fs::create_dir_all(&notes)?;
    let (mut layers, mut diff_ids) = (vec![], vec![]);
    for l in &meta.layers {
        let note = notes.join(l.digest.trim_start_matches("sha256:"));
        let known = fs::read_to_string(&note).ok().and_then(|t| {
            let mut w = t.split_whitespace();
            let (digest, size, diff) = (w.next()?.to_string(), w.next()?.parse::<u64>().ok()?, w.next()?.to_string());
            blobs.join(digest.trim_start_matches("sha256:")).is_file().then_some((digest, size, diff))
        });
        let (digest, size, diff) = match known {
            Some(k) => k,
            None => {
                let source = store.layer_path(&l.digest)?;
                if !source.is_dir() {
                    return Err(err(format!("layer {} of {} is missing from the store", &l.digest[7..19], r.display())));
                }
                let part = blobs.join(format!("packing-{}", std::process::id()));
                let p = pack(&source, &part)?;
                fs::rename(&part, blobs.join(p.digest.trim_start_matches("sha256:")))?;
                put(&note, format!("{} {} {}", p.digest, p.size, p.diff_id).as_bytes())?;
                (p.digest, p.size, p.diff_id)
            }
        };
        layers.push((digest, size));
        diff_ids.push(diff);
    }
    let config = serde_json::to_vec(&config_json(&meta, &diff_ids))?;
    let config_digest = format!("sha256:{}", sha(&config));
    put(&blobs.join(config_digest.trim_start_matches("sha256:")), &config)?;
    let manifest = serde_json::to_vec(&manifest_json((&config_digest, config.len() as u64), &layers))?;
    let digest = format!("sha256:{}", sha(&manifest));
    put(&blobs.join(digest.trim_start_matches("sha256:")), &manifest)?;
    Ok(Shared { manifest, digest })
}
