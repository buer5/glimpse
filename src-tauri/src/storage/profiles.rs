//! Saved model setups ("主力深度", "日常省钱", "公司中转" …): provider, address, models and key,
//! switched in one go. They live in the config file next to the setup in use; keys stay
//! encrypted with DPAPI as there.

use crate::storage::config::{AppConfig, ProviderKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProfile {
    pub id: String,
    pub name: String,
    pub provider: ProviderKind,
    pub base_url: String,
    pub light_model: String,
    pub deep_model: String,
    #[serde(default)]
    pub voice_model: String,
    #[serde(default)]
    pub api_key_encrypted: Option<String>,
}

impl ModelProfile {
    pub fn matches(&self, cfg: &AppConfig) -> bool {
        self.provider == cfg.provider
            && self.base_url == cfg.base_url
            && self.light_model == cfg.light_model
            && self.deep_model == cfg.deep_model
            && self.voice_model == cfg.voice_model
            && self.api_key_encrypted == cfg.api_key_encrypted
    }
}

/// A saved setup as the settings page lists it; the key itself never leaves the backend.
#[derive(Debug, Clone, Serialize)]
pub struct ProfileView {
    pub id: String,
    pub name: String,
    pub provider: ProviderKind,
    pub base_url: String,
    pub light_model: String,
    pub deep_model: String,
    pub has_key: bool,
    /// The setup in use is exactly this one.
    pub active: bool,
    /// Asked when the main connection is out (`llm::backup`).
    pub backup: bool,
}

pub fn list(cfg: &AppConfig) -> Vec<ProfileView> {
    cfg.profiles
        .iter()
        .map(|p| ProfileView {
            id: p.id.clone(),
            name: p.name.clone(),
            provider: p.provider,
            base_url: p.base_url.clone(),
            light_model: p.light_model.clone(),
            deep_model: p.deep_model.clone(),
            has_key: p.api_key_encrypted.as_deref().is_some_and(|k| !k.is_empty()),
            active: p.matches(cfg),
            backup: p.id == cfg.backup_profile,
        })
        .collect()
}

/// Saves the setup in use under `name`, replacing a saved one of the same name.
pub fn save_current(cfg: &mut AppConfig, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("给这套配置起个名字".into());
    }
    if name.chars().count() > 20 {
        return Err("名字最多 20 个字".into());
    }
    let id = cfg.profiles.iter().find(|p| p.name == name).map_or_else(|| uuid::Uuid::new_v4().to_string(), |p| p.id.clone());
    let profile = ModelProfile {
        id: id.clone(),
        name: name.to_string(),
        provider: cfg.provider,
        base_url: cfg.base_url.clone(),
        light_model: cfg.light_model.clone(),
        deep_model: cfg.deep_model.clone(),
        voice_model: cfg.voice_model.clone(),
        api_key_encrypted: cfg.api_key_encrypted.clone(),
    };
    match cfg.profiles.iter_mut().find(|p| p.id == id) {
        Some(slot) => *slot = profile,
        None => cfg.profiles.push(profile),
    }
    Ok(id)
}

/// Puts a saved setup in use.
pub fn switch(cfg: &mut AppConfig, id: &str) -> Result<(), String> {
    let p = cfg.profiles.iter().find(|p| p.id == id).cloned().ok_or("这套配置已经不在了")?;
    cfg.provider = p.provider;
    cfg.base_url = p.base_url;
    cfg.light_model = p.light_model;
    cfg.deep_model = p.deep_model;
    cfg.voice_model = p.voice_model;
    cfg.api_key_encrypted = p.api_key_encrypted;
    Ok(())
}

pub fn delete(cfg: &mut AppConfig, id: &str) {
    cfg.profiles.retain(|p| p.id != id);
    if cfg.backup_profile == id {
        cfg.backup_profile.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_switches_and_tells_which_is_in_use() {
        let mut cfg = AppConfig::default();
        let daily = save_current(&mut cfg, "日常省钱").unwrap();
        cfg.deep_model = "big-model".into();
        cfg.api_key_encrypted = Some("enc-b".into());
        let deep = save_current(&mut cfg, "主力深度").unwrap();
        assert_eq!(list(&cfg).iter().map(|p| (p.name.as_str(), p.active, p.has_key)).collect::<Vec<_>>(), [("日常省钱", false, false), ("主力深度", true, true)]);

        switch(&mut cfg, &daily).unwrap();
        assert_eq!((cfg.deep_model.as_str(), cfg.api_key_encrypted.as_deref()), (AppConfig::default().deep_model.as_str(), None));
        assert!(list(&cfg)[0].active);
        // Saving under a used name replaces that setup.
        assert_eq!(save_current(&mut cfg, "主力深度").unwrap(), deep);
        assert_eq!(cfg.profiles.len(), 2);
        delete(&mut cfg, &deep);
        assert!(switch(&mut cfg, &deep).is_err());
        assert!(save_current(&mut cfg, "  ").is_err());
    }
}
