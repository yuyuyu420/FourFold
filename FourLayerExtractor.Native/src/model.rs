use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PasswordEntry { pub name: String, pub password: String }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub entries: Vec<PasswordEntry>,
    pub last_passwords: Vec<String>,
    pub last_preset_names: Vec<String>,
    pub layer_engines: Vec<u8>,
    pub layer_enabled: Vec<bool>,
    pub use_ram_disk: bool,
    pub ram_disk_size_mb: u32,
    pub temp_path: String,
    pub output_path: String,
    pub delete_outer: bool,
    pub pea_zip_form: i32,
    pub parallelism: usize,
    /// true：以最后实际处理层的倒数第二层归档名建文件夹（仅一层用该层名）；false：直接放进输出目录。
    pub folder_per_archive: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            entries: vec![PasswordEntry { name: "爱坤".into(), password: "爱坤".into() }, PasswordEntry { name: "ikun".into(), password: "ikun".into() }],
            last_passwords: vec!["ikun".into(), "爱坤".into(), "爱坤".into(), "ikun".into(), String::new(), String::new(), String::new(), String::new()],
            last_preset_names: vec!["ikun".into(), "爱坤".into(), "爱坤".into(), "ikun".into(), String::new(), String::new(), String::new(), String::new()], layer_engines: vec![0; 8],
            layer_enabled: vec![true,true,true,true,false,false,false,false], use_ram_disk: false,
            ram_disk_size_mb: 4096, temp_path: String::new(), output_path: String::new(), delete_outer: false,
            pea_zip_form: -1, parallelism: 2, folder_per_archive: true,
        }
    }
}
impl Settings {
    pub fn normalize(&mut self) {
        let defaults = Self::default();
        for i in self.last_passwords.len()..8 { self.last_passwords.push(defaults.last_passwords[i].clone()); }
        self.last_passwords.truncate(8); self.last_preset_names.resize(8, String::new()); self.last_preset_names.truncate(8);
        self.layer_engines.resize(8, 0); self.layer_engines.truncate(8); for engine in &mut self.layer_engines { *engine = (*engine).min(3); }
        for i in self.layer_enabled.len()..8 { self.layer_enabled.push(defaults.layer_enabled[i]); } self.layer_enabled.truncate(8);
        self.entries.retain(|e| !e.name.trim().is_empty());
        for entry in defaults.entries {
            if !self.entries.iter().any(|existing| existing.name == entry.name) {
                self.entries.push(entry);
            }
        }
        if !(128..=262144).contains(&self.ram_disk_size_mb) { self.ram_disk_size_mb = 4096; }
        if !(1..=4).contains(&self.parallelism) { self.parallelism = 2; }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Engine { Auto=0, PeaZip=1, SevenZip=2, Paranoia=3 }
impl Engine {
    pub fn from_u8(value: u8) -> Self { match value { 1=>Self::PeaZip, 2=>Self::SevenZip, 3=>Self::Paranoia, _=>Self::Auto } }
    pub fn label(self) -> &'static str { match self { Self::Auto=>"自动", Self::PeaZip=>"PEA", Self::SevenZip=>"7-Zip", Self::Paranoia=>"Paranoia" } }
}
#[derive(Clone, Debug)]
pub struct Layer { pub number: usize, pub engine: Engine, pub password: String }
#[derive(Clone, Debug)]
pub struct Request {
    pub inputs: Vec<PathBuf>, pub output: PathBuf, pub temp_base: PathBuf, pub layers: Vec<Layer>,
    pub parallelism: usize, pub delete_outer: bool, pub vault_passwords: Vec<String>,
    pub folder_per_archive: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct WorkProgress {
    pub index: usize,
    pub layer: Option<usize>,
    pub operation: u64,
    pub phase: &'static str,
    pub unit: &'static str,
    pub completed: u64,
    pub total: Option<u64>,
    pub read_bytes: Option<u64>,
    pub written_bytes: Option<u64>,
    pub elapsed_ms: u64,
    pub finished: bool,
}
#[derive(Clone, Debug)]
pub enum Event {
    Log(String), Status(String), Progress { finished: usize, total: usize },
    Task { index: usize, state: String, detail: String },
    TaskOutputs { index: usize, input: PathBuf, outputs: Vec<PathBuf> },
    WorkProgress(WorkProgress),
    /// 已解密并写出的增量字节数（用于实时速度显示）。
    Bytes { delta: u64 },
}
pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;
#[derive(Clone, Debug, Default)]
pub struct BatchReport { pub succeeded: usize, pub failures: Vec<(PathBuf, String)>, pub outputs: Vec<PathBuf> }
