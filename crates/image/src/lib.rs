//! OCI images: parse references, pull from a registry, keep layers deduplicated on disk.
mod add;
mod archive;
mod auth;
pub mod dockerfile;
mod error;
mod http;
mod ignore;
mod info;
mod layer;
mod pack;
mod pull;
mod push;
mod reference;
mod remote;
mod search;
mod share;
mod store;

pub use error::{Error, Result};
pub use add::{extract_archive, fetch_url, is_url, url_filename};
pub use archive::{load, save};
pub use auth::{base64 as base64_encode, base64_decode, login, logins, logout};
pub use ignore::{expand_glob, expand_with, Ignore};
pub use info::{history, inspect, manifest_inspect, HistoryRow};
pub use pull::{pull, pull_for, pull_into};
pub use search::{search, Hit};
pub use share::{export, is_local, Shared};
#[cfg(target_os = "linux")]
pub use layer::unpack_rootless;
pub use push::{push, push_platforms};
pub use reference::{normalize_registry, Reference, HUB};
pub use store::{dir_size, Health, ImageMeta, LayerRef, Store};
