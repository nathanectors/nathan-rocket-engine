use crate::experiments::{Experiment, RunRecord};
use anyhow::{bail, Context, Result};
use esc_core::config::Config;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub config: Config,
    pub verified: Vec<String>,
    pub unverified: Vec<String>,
    pub notes: String,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "WANGCL 40A — experimental".into(),
            config: Config::default(),
            verified: vec![],
            unverified: vec![
                "3.3 V acceptance".into(),
                "1000 µs stop".into(),
                "1500 µs neutral".into(),
                "2000 µs maximum".into(),
                "Arming and calibration protocol".into(),
            ],
            notes: "Hypotheses only. No manufacturer specifications verified.".into(),
        }
    }
}
#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}
impl Store {
    pub fn new(root: PathBuf) -> Result<Self> {
        for dir in ["profiles", "experiments", "results"] {
            fs::create_dir_all(root.join(dir))?;
        }
        let s = Self { root };
        if s.profiles()?.is_empty() {
            s.save_profile(Profile::default())?;
        }
        Ok(s)
    }
    fn save<T: Serialize>(&self, dir: &str, value: &T) -> Result<PathBuf> {
        let data = serde_json::to_vec_pretty(value)?;
        let mut i = 0;
        loop {
            let p = self
                .root
                .join(dir)
                .join(format!("{}-{i}.json", timestamp()));
            let mut file = match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    i += 1;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            use std::io::Write;
            file.write_all(&data)?;
            file.sync_all()?;
            return Ok(p);
        }
    }
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        load(&self.root.join("profiles"))
    }
    pub fn experiments(&self) -> Result<Vec<Experiment>> {
        load(&self.root.join("experiments"))
    }
    pub fn results(&self) -> Result<Vec<RunRecord>> {
        load(&self.root.join("results"))
    }
    pub fn save_profile(&self, p: Profile) -> Result<PathBuf> {
        p.config.validate().map_err(anyhow::Error::msg)?;
        if p.name.trim().is_empty()
            || p.name.len() > 120
            || p.notes.len() > 10000
            || p.verified.len() > 100
            || p.unverified.len() > 100
        {
            bail!("Invalid profile metadata");
        }
        self.save("profiles", &p)
    }
    pub fn save_experiment(&self, e: &Experiment) -> Result<PathBuf> {
        e.validate()?;
        self.save("experiments", e)
    }
    pub fn save_result(&self, r: &RunRecord) -> Result<PathBuf> {
        self.save("results", r)
    }
}
fn load<T: serde::de::DeserializeOwned>(dir: &Path) -> Result<Vec<T>> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.sort();
    let mut out = vec![];
    for p in paths {
        if p.extension().is_some_and(|e| e == "json") {
            out.push(
                serde_json::from_slice(&fs::read(&p)?)
                    .with_context(|| format!("Invalid saved document {}", p.display()))?,
            );
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verified_results_are_append_only() {
        let dir = std::env::temp_dir().join(format!(
            "nathan-store-{}-{}",
            std::process::id(),
            timestamp()
        ));
        let s = Store::new(dir.clone()).unwrap();
        let mut p = Profile::default();
        p.verified.push("Observed 50 Hz on analyser".into());
        s.save_profile(p).unwrap();
        assert_eq!(s.profiles().unwrap().len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
