//! `docker kubernetes deploy`: bring up a project that has a `skaffold.yaml`, without skaffold: build each image of
//! `build.artifacts` with this engine (the cluster pulls them from it) and apply the `manifests.rawYaml` files.
//! Skaffold's hooks, file sync and port forwarding are not run.
use serde_yaml::Value;
use std::{
    error::Error,
    path::{Path, PathBuf},
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

#[derive(Debug, PartialEq)]
pub struct Image {
    pub name: String,
    pub context: PathBuf,
    pub dockerfile: PathBuf,
}

#[derive(Debug, PartialEq)]
pub struct Project {
    pub images: Vec<Image>,
    pub manifests: Vec<PathBuf>,
}

/// What `text` (a skaffold.yaml in `dir`) builds and applies.
pub fn parse(text: &str, dir: &Path) -> Res<Project> {
    let v: Value = serde_yaml::from_str(text)?;
    let list = |v: &Value| v.as_sequence().cloned().unwrap_or_default();
    let mut images = vec![];
    for a in list(&v["build"]["artifacts"]) {
        let name = a["image"].as_str().ok_or("an artifact has no image name")?.to_string();
        let context = dir.join(a["context"].as_str().unwrap_or("."));
        let dockerfile = context.join(a["docker"]["dockerfile"].as_str().unwrap_or("Dockerfile"));
        images.push(Image { name, context, dockerfile });
    }
    // skaffold 4 writes `manifests.rawYaml`, older files `deploy.kubectl.manifests`
    let mut manifests = list(&v["manifests"]["rawYaml"]);
    manifests.extend(list(&v["deploy"]["kubectl"]["manifests"]));
    let manifests: Vec<PathBuf> = manifests.iter().filter_map(Value::as_str).map(|m| dir.join(m)).collect();
    if let Some(odd) = manifests.iter().find(|m| m.to_string_lossy().contains('*')) {
        return Err(format!("{}: patterns in rawYaml are not supported, list the files", odd.display()).into());
    }
    if images.is_empty() && manifests.is_empty() {
        return Err("nothing to build or apply in this file".into());
    }
    Ok(Project { images, manifests })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_artifacts_and_manifests() {
        let p = parse(
            "build:\n  artifacts:\n    - image: web\n      context: client\n      docker: {dockerfile: dockerfile}\n    - image: api\nmanifests:\n  rawYaml: [k8s/a.yml, k8s/b.yml]\n",
            Path::new("/p"),
        )
        .unwrap();
        assert_eq!(p.images[0], Image { name: "web".into(), context: "/p/client".into(), dockerfile: PathBuf::from("/p/client").join("dockerfile") });
        assert_eq!(p.images[1].dockerfile, Path::new("/p").join(".").join("Dockerfile"));
        assert_eq!(p.manifests, [Path::new("/p").join("k8s/a.yml"), Path::new("/p").join("k8s/b.yml")]);
        assert!(parse("apiVersion: x", Path::new(".")).is_err());
        assert!(parse("manifests: {rawYaml: ['k8s/*.yml']}", Path::new(".")).is_err());
    }
}
